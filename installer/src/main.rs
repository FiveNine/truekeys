//! truekeys installer: pick the game folder, press Install. Windows (with truekeys.dll beside it,
//! from the release zip) and Linux (one file).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod core;
mod ini;
#[cfg(windows)]
mod fonts;
mod hash;
mod payload;
mod pengvin;
mod vodka;

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use eframe::egui;

use crate::core::{Loader, Status};

fn main() -> eframe::Result<()> {
    // `truekeys-installer --install <dir>` / `--uninstall <dir>` / `--status <dir>`: the same
    // without a window (scripts, a terminal). --install takes --pengvin / --no-pengvin and --vodka /
    // --no-vodka after the folder; without them, those parts stay as the folder has them (a new
    // install: not set up).
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `--fonts` (Windows): which system fonts the window would use (it carries none of its own).
    #[cfg(windows)]
    if args.as_slice() == ["--fonts"] {
        attach_console();
        match fonts::system() {
            Ok(defs) => println!("{:?}", defs.families),
            Err(e) => eprintln!("error: {e}"),
        }
        return Ok(());
    }
    if let [flag, dir, rest @ ..] = args.as_slice() {
        attach_console();
        let dir = Path::new(dir);
        let mut log = Vec::new();
        let config = pengvin::config();
        let usage = "--install, --uninstall or --status, then the game folder; after --install's: --pengvin or --no-pengvin, --vodka or --no-vodka";
        let result = match (flag.as_str(), rest) {
            ("--install", options) => install_options(options).and_then(|(pengvin, vodka)| {
                if cfg!(windows) && pengvin == Some(true) {
                    return Err("PengVIn is a Linux host: use the Linux installer".into());
                }
                core::install(dir, pengvin, vodka, config.as_deref(), &mut log)
            }),
            ("--uninstall", []) => core::uninstall(dir, config.as_deref(), &mut log),
            ("--status", []) => core::inspect(dir).map(|s| log.push(describe(&s).0)).map_err(|e| e.to_string()),
            (_, rest) => Err(format!("unknown option {} ({usage})", rest.first().map_or(flag.as_str(), String::as_str))),
        };
        for line in &log {
            println!("{line}");
        }
        if let Err(e) = result {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("truekeys installer")
            .with_inner_size([640.0, 460.0])
            .with_min_inner_size([480.0, 360.0]),
        ..Default::default()
    };
    eframe::run_native(
        "truekeys installer",
        options,
        Box::new(|cc| {
            #[cfg(windows)]
            if let Err(e) = fonts::install(&cc.egui_ctx) {
                rfd::MessageDialog::new()
                    .set_title("truekeys installer")
                    .set_description(format!("Can't show the window: {e}.\n\nThe command line works without it: truekeys-installer --install <game folder>"))
                    .set_level(rfd::MessageLevel::Error)
                    .show();
                return Err(e.into());
            }
            #[cfg(not(windows))]
            let _ = cc;
            Ok(Box::new(App::new()))
        }),
    )
}

/// Windows: a window program has no console; from a terminal, print to the terminal's.
#[cfg(windows)]
fn attach_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    // SAFETY: a plain Win32 call; failing (no parent console) leaves output where it was.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

#[cfg(not(windows))]
fn attach_console() {}

/// --install's options: (PengVIn, VODKA), each `None` when not given.
fn install_options(options: &[String]) -> Result<(Option<bool>, Option<bool>), String> {
    let (mut pengvin, mut vodka) = (None, None);
    for o in options {
        match o.as_str() {
            "--pengvin" => pengvin = Some(true),
            "--no-pengvin" => pengvin = Some(false),
            "--vodka" => vodka = Some(true),
            "--no-vodka" => vodka = Some(false),
            _ => return Err(format!("unknown option {o} (after --install's folder: --pengvin or --no-pengvin, --vodka or --no-vodka)")),
        }
    }
    Ok((pengvin, vodka))
}

/// A status in words, and whether it is good news.
fn describe(s: &Status) -> (String, bool) {
    let Some(game) = &s.game else {
        return ("No supported game exe in this folder. Pick the folder that has the game's .exe.".into(), false);
    };
    let game = core::file_name(game);
    let pengvin = match (s.pengvin(), s.vodka) {
        (true, true) => " It is set up for PengVIn and VODKA too.",
        (true, false) => " It is set up for PengVIn too.",
        (false, true) => " It is set up for VODKA too.",
        (false, false) => "",
    };
    match s.loader {
        Loader::Truekeys { current: true } => (format!("truekeys is installed and up to date ({game}).{pengvin}"), true),
        Loader::Truekeys { current: false } => (format!("An older truekeys is installed ({game}). Update to this version.{pengvin}"), true),
        Loader::Original => (format!("Supported game found ({game}). Ready to install."), true),
        Loader::Missing if s.original_kept => (format!("Supported game found ({game}). Ready to install."), true),
        Loader::Missing => (format!("The game's {} is missing: restore the game's files first.", core::LOADER), false),
        Loader::Unknown => (format!("{} here isn't the game's own (another mod?). Put the game's file back first.", core::LOADER), false),
    }
}

enum Job {
    Inspect,
    Install,
    Uninstall,
}

/// A finished job: the folder's status after it, and its log.
struct Done {
    status: Result<Status, String>,
    log: Vec<String>,
    error: Option<String>,
}

struct App {
    folder: String,
    /// Set up for PengVIn too, once the user has picked (shown on Linux). Until then: as the folder
    /// has it.
    pengvin: Option<bool>,
    /// The same for VODKA (shown everywhere).
    vodka: Option<bool>,
    status: Option<Result<Status, String>>,
    log: Vec<String>,
    busy: Option<mpsc::Receiver<Done>>,
}

impl App {
    fn new() -> Self {
        App { folder: String::new(), pengvin: None, vodka: None, status: None, log: Vec::new(), busy: None }
    }

    fn run(&mut self, job: Job, ctx: &egui::Context) {
        let dir = PathBuf::from(self.folder.trim());
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let on_pengvin = self.pengvin;
        let on_vodka = self.vodka;
        std::thread::spawn(move || {
            let mut log = Vec::new();
            let config = pengvin::config();
            let config = config.as_deref();
            let error = match job {
                Job::Inspect => None,
                Job::Install => core::install(&dir, on_pengvin, on_vodka, config, &mut log).err(),
                Job::Uninstall => core::uninstall(&dir, config, &mut log).err(),
            };
            let status = core::inspect(&dir).map_err(|e| format!("can't read {}: {e}", dir.display()));
            let _ = tx.send(Done { status, log, error });
            ctx.request_repaint();
        });
        self.busy = Some(rx);
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(rx) = &self.busy {
            if let Ok(done) = rx.try_recv() {
                self.busy = None;
                self.status = Some(done.status);
                if !done.log.is_empty() || done.error.is_some() {
                    self.log = done.log;
                    if let Some(e) = done.error {
                        self.log.push(format!("Stopped: {e}"));
                    }
                }
            }
        }
        let busy = self.busy.is_some();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("truekeys");
            ui.label("Native keyboard & mouse controls. Pick the game folder (the one with the game's .exe), then Install.");
            ui.label("Nothing about your host needs changing: start the game the way you always do.");
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.label("Game folder");
                let edit = ui.add_enabled(!busy, egui::TextEdit::singleline(&mut self.folder).desired_width(ui.available_width() - 90.0));
                if edit.lost_focus() && !self.folder.trim().is_empty() {
                    self.run(Job::Inspect, ctx);
                }
                if ui.add_enabled(!busy, egui::Button::new("Browse…")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_title("The game folder").pick_folder() {
                        self.folder = p.display().to_string();
                        self.log.clear();
                        self.run(Job::Inspect, ctx);
                    }
                }
            });
            ui.add_space(6.0);

            let status = self.status.as_ref();
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Working…");
                });
            } else if let Some(s) = status {
                match s {
                    Ok(s) => {
                        let (text, good) = describe(s);
                        let colour = if good { ui.visuals().text_color() } else { ui.visuals().warn_fg_color };
                        ui.colored_label(colour, text);
                        if !s.patched_copies.is_empty() {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                "An older truekeys (a patched copy of the game) is here; it isn't needed any more. Uninstall removes it.",
                            );
                        }
                    }
                    Err(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                    }
                }
            } else {
                ui.label(" ");
            }
            ui.add_space(6.0);

            let st = status.and_then(|s| s.as_ref().ok());
            let can_install = st.is_some_and(|s| s.game.is_some() && describe(s).1);
            let installed = st.is_some_and(Status::anything);
            let label = match st {
                Some(s) if s.up_to_date() => "Reinstall",
                Some(s) if s.installed() => "Update",
                _ => "Install",
            };
            #[cfg(not(windows))]
            {
                let mut on = self.pengvin.unwrap_or(st.is_some_and(|s| s.pengvin()));
                let picked = ui.add_enabled(!busy, egui::Checkbox::new(&mut on, "I use PengVIn (native Linux)"))
                    .on_hover_text("Puts a second file in the game folder and switches PengVIn's own keyboard and mouse mode off in its config.toml. Uninstall, or Install without this, puts both back. Other hosts don't need it and aren't affected.");
                if picked.changed() {
                    self.pengvin = Some(on);
                }
                ui.add_space(6.0);
            }
            {
                let mut on = self.vodka.unwrap_or(st.is_some_and(|s| s.vodka));
                let picked = ui.add_enabled(!busy, egui::Checkbox::new(&mut on, "I use VODKA"))
                    .on_hover_text("Switches VODKA's own keyboard and mouse mode off (Enabled = 0 in its bindings.ini), so truekeys' keys and mouse are the only ones. If VODKA's launcher uses another bindings file, truekeys switches it off there at the first start and asks for one restart. Uninstall, or Install without this, puts it back. Other hosts don't need it.");
                if picked.changed() {
                    self.vodka = Some(on);
                }
                ui.add_space(6.0);
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy && can_install, egui::Button::new(label).min_size(egui::vec2(110.0, 30.0))).clicked() {
                    self.run(Job::Install, ctx);
                }
                if ui.add_enabled(!busy && installed, egui::Button::new("Uninstall").min_size(egui::vec2(110.0, 30.0))).clicked() {
                    self.run(Job::Uninstall, ctx);
                }
            });
            ui.add_space(10.0);

            egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                for line in &self.log {
                    ui.label(egui::RichText::new(line).monospace());
                }
            });
        });
    }
}
