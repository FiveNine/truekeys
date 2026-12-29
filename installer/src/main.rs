//! truekeys: installs the plug-in into the game folder and edits its key bindings. Windows (with
//! truekeys.dll beside it, from the release zip) and Linux (one file).
#![cfg_attr(windows, windows_subsystem = "windows")]

extern crate alloc;

// Reuse the game's INI parser for presets with an implicit native source.
// A legacy keybind can reset earlier native entries, and an alias can
// claim the grate's internal key without any edit under [native].
#[allow(dead_code)]
#[path = "../../crates/controls/src/config.rs"]
mod config;
#[allow(dead_code)]
#[path = "../../crates/controls/src/grate.rs"]
mod grate;

#[macro_use]
mod i18n;

#[allow(dead_code)] // wired up step by step
mod app;
mod core;
#[allow(dead_code)] // filled in step by step; the Bindings tab uses it
mod editor;
mod ini;
#[cfg(windows)]
mod fonts;
mod hash;
mod payload;
mod pengvin;
mod ui;
mod vodka;

use std::path::Path;

use eframe::egui;


fn main() -> eframe::Result<()> {
    // `truekeys --install <dir>` / `--uninstall <dir>` / `--status <dir>`: the same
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
            ("--status", []) => core::inspect(dir).map(|s| log.push(ui::install::describe(&s).0)).map_err(|e| e.to_string()),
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
            .with_title("truekeys")
            .with_app_id("truekeys")
            // Windows and X11 show this; Wayland's taskbar uses the desktop entry (Settings adds it).
            .with_icon(ui::logo::window_icon())
            .with_inner_size([1600.0, 960.0])
            .with_min_inner_size([980.0, 640.0]),
        // No dithering: its noise moves image pixels by a level (the logo is drawn pixel for
        // pixel, src/ui/logo.rs), and the UI's flat colours have no banding for it to hide.
        dithering: false,
        ..Default::default()
    };
    eframe::run_native(
        "truekeys",
        options,
        Box::new(|cc| {
            #[cfg(windows)]
            if let Err(e) = fonts::install(&cc.egui_ctx) {
                rfd::MessageDialog::new()
                    .set_title("truekeys")
                    .set_description(format!("Can't show the window: {e}.\n\nThe command line works without it: truekeys --install <game folder>"))
                    .set_level(rfd::MessageLevel::Error)
                    .show();
                return Err(e.into());
            }
            #[cfg(not(windows))]
            ui::theme::linux_fonts(&cc.egui_ctx);
            Ok(Box::new(ui::App::new(cc)))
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
