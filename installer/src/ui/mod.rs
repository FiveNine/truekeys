//! The window: a top bar with the tabs (Install, Bindings, Settings) and the game's state, the
//! tab's page, and short notes ("toasts") in the corner.

use crate::i18n::tr;
pub mod bindings;
mod live;
pub mod install;
pub mod logo;
pub mod settings;
pub mod theme;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};

use crate::app::engine::{self, Outcome, Request};
use crate::app::hotkeys::Action;
use crate::app::{backups, data, files, game, hotkeys, pending, profiles::Profiles};

/// What every tab shares: settings, profiles, the game's state, notes for the user.
pub struct Shared {
    pub data_dir: PathBuf,
    pub settings: data::Settings,
    pub profiles: Profiles,
    game: game::Presence,
    monitor: game::Monitor,
    last_poll: Option<(Instant, String)>,
    toasts: Vec<Toast>,
    pub hotkeys: Option<hotkeys::Hotkeys>,
    job: Option<SaveJob>,
    /// A folder entry or game exit can happen while another save occupies the worker.
    check_pending: bool,
    /// The last save's outcome (the Bindings tab shows it).
    pub last_outcome: Option<Outcome>,
    /// Bumped after every save, so views reading truekeys.ini know to read it again.
    pub ini_generation: u64,
    ctx: egui::Context,
    /// A tab asked to show the Install tab.
    pub show_install: bool,
}

/// The game can exit or the user can switch folders while a save waits
/// for the runtime to acknowledge the reload.
struct SaveJob {
    rx: std::sync::mpsc::Receiver<Outcome>,
    profile: Option<String>,
    folder: String,
}

struct Toast {
    text: String,
    ok: bool,
    at: Instant,
}

impl Shared {
    fn new(ctx: &egui::Context) -> Shared {
        let data_dir = data::data_dir();
        let settings = data::Settings::load(&data_dir);
        crate::i18n::set(settings.language);
        let profiles = Profiles::load(&data_dir);
        let wake = ctx.clone();
        let hotkeys = Some(hotkeys::Hotkeys::new(move || wake.request_repaint()));
        let mut s = Shared {
            data_dir,
            settings,
            profiles,
            game: game::Presence::Closed,
            monitor: game::Monitor::default(),
            last_poll: None,
            toasts: Vec::new(),
            hotkeys,
            job: None, check_pending: false,
            last_outcome: None,
            ini_generation: 0,
            ctx: ctx.clone(),
            show_install: false,
        };
        s.register_hotkeys();
        s
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Saves `text` as the game's truekeys.ini, safely (app::engine), in the background.
    /// `profile`: the profile this applies, which becomes the active one.
    pub fn apply(&mut self, text: String, label: &str, profile: Option<String>) {
        self.start_save(text, label, profile, None);
    }

    fn start_save(&mut self, text: String, label: &str, profile: Option<String>, expected: Option<String>) {
        if self.job.is_some() {
            self.toast(tr("Wait a moment: the last save isn't finished."), false);
            return;
        }
        let folder = self.settings.game_folder.trim();
        if folder.is_empty() {
            self.toast(tr("Choose the game folder first (Install tab)."), false);
            return;
        }
        let req = Request {
            folder: PathBuf::from(folder),
            text,
            preset: profile.is_some(),
            label: label.to_string(),
            running: self.game.running(),
            expected,
            rollback: self.settings.auto_rollback,
            backups_dir: self.backups_dir(),
            backups_keep: self.settings.backups_keep,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = self.ctx.clone();
        let language = self.settings.language;
        std::thread::spawn(move || {
            crate::i18n::set(language);
            let _ = tx.send(engine::apply(&req));
            ctx.request_repaint();
        });
        self.job = Some(SaveJob { rx, profile, folder: folder.to_owned() });
    }

    fn finish_job(&mut self) {
        let Some(job) = &self.job else { return };
        let Ok(mut out) = job.rx.try_recv() else { return };
        let SaveJob { profile, folder, .. } = self.job.take().unwrap();
        let here = folder == self.settings.game_folder.trim();
        if out.error.is_none() && !out.rolled_back {
            let staged = out.staged.as_deref().zip(out.staged_base.as_deref());
            match pending::update(&self.data_dir, &mut self.settings, &folder, &out.label, staged) {
                Ok(()) => {
                    if here {
                        if let Some(id) = profile {
                            self.settings.active_profile = id;
                        }
                        self.check_pending |= staged.is_some();
                    }
                    self.save_settings();
                }
                Err(e) => out.error = Some(format!("{}: {e}", self.data_dir.display())),
            }
        }
        let (text, ok) = out.describe();
        self.toast(text, ok);
        if here {
            self.ini_generation += 1;
            self.last_outcome = Some(out);
        }
    }

    fn pending(&self) -> Option<String> {
        pending::read(&self.data_dir, &self.settings).ok().flatten().map(|p| p.text)
    }

    /// Always read the selected folder's record again before writing it.
    fn flush_pending(&mut self) {
        if self.game.running() || self.busy() || self.settings.game_folder.trim().is_empty() {
            return;
        }
        match pending::read(&self.data_dir, &self.settings) {
            Ok(Some(edit)) => {
                let label = tr_format!("{} (native keys)", edit.label);
                self.start_save(edit.text, &label, None, Some(edit.expected));
            }
            Ok(None) => {}
            Err(e) => self.toast(format!("{}: {e}", self.data_dir.display()), false),
        }
    }

    /// (Re)registers the global hotkeys from the profiles and settings.
    pub fn register_hotkeys(&mut self) {
        let mut wanted: Vec<(String, Action)> = self.profiles.list.iter().filter(|p| !p.hotkey.is_empty()).map(|p| (p.hotkey.clone(), Action::Profile(p.id.clone()))).collect();
        wanted.push((self.settings.cycle_hotkey.clone(), Action::Cycle));
        wanted.push((self.settings.panic_hotkey.clone(), Action::Restore));
        if let Some(h) = &mut self.hotkeys {
            h.set(&wanted);
        }
    }

    /// Why a hotkey isn't working (None when it is).
    pub fn hotkey_problem(&self, text: &str) -> Option<String> {
        let h = self.hotkeys.as_ref()?;
        if !h.available() && !text.is_empty() {
            return Some(tr("Hotkeys aren't available here (Linux: they need X11 or XWayland).").into());
        }
        h.failed.get(text).cloned()
    }

    /// Puts a preset in the game (one of yours by id, or a built-in one: `builtin:<id>`).
    pub fn apply_profile(&mut self, id: &str) {
        if let Some((name, text)) = builtin_preset(id) {
            self.apply(text, &name, Some(id.to_string()));
            return;
        }
        let Some(p) = self.profiles.get(id).cloned() else { return };
        match self.profiles.text(id) {
            Some(text) => self.apply(text, &p.name, Some(p.id)),
            None => self.toast(tr_format!("Couldn't read the preset {}.", p.name), false),
        }
    }

    /// The preset in use: (id, name, built in).
    pub fn active_preset(&self) -> Option<(String, String, bool)> {
        let id = &self.settings.active_profile;
        if let Some(preset) = builtin_info(id) {
            return Some((id.clone(), tr(preset.label).to_string(), true));
        }
        self.profiles.get(id).map(|p| (p.id.clone(), p.name.clone(), false))
    }

    /// Puts back the newest backup (the file as it was before the last change).
    pub fn restore_latest(&mut self) {
        match backups::list(&self.backups_dir()).first() {
            Some(b) => match files::read_checked(&b.path).ok() {
                Some(text) => self.apply(text, tr("Last backup"), None),
                None => self.toast(tr("Couldn't read the newest backup."), false),
            },
            None => self.toast(tr("There's no backup to go back to yet."), false),
        }
    }

    fn hotkey_actions(&mut self) {
        let pressed = self.hotkeys.as_ref().map(|h| h.pressed()).unwrap_or_default();
        for a in pressed {
            match a {
                Action::Profile(id) => self.apply_profile(&id),
                Action::Cycle => match self.profiles.next_after(&self.settings.active_profile).map(|p| p.id.clone()) {
                    Some(id) => self.apply_profile(&id),
                    None => self.toast(tr("There are no profiles to switch between."), false),
                },
                Action::Restore => self.restore_latest(),
            }
        }
    }

    /// Every frame: finished saves, hotkeys, the game's state.
    fn tick(&mut self, ctx: &egui::Context) {
        let same_folder = self.last_poll.as_ref().is_some_and(|(_, path)| path == self.settings.game_folder.trim());
        if !same_folder {
            self.last_outcome = None;
        }
        self.finish_job();
        let was_running = self.game.running();
        // A save can finish after the exit poll. Check for a restart before flushing.
        if self.check_pending && !self.busy() && !was_running {
            self.last_poll = None;
        }
        self.poll(ctx);
        let running = self.game.running();
        if same_folder && running != was_running {
            self.toast(if running { tr("The game started.") } else { tr("The game closed.") }, true);
        }
        // Returning to a folder is its own first poll. No exit notification is needed.
        self.check_pending = !running && (!same_folder || was_running || self.check_pending);
        self.hotkey_actions();
        if self.check_pending && !self.busy() {
            self.check_pending = false;
            self.flush_pending();
        }
    }

    pub fn save_settings(&mut self) {
        if let Err(e) = self.settings.save(&self.data_dir) {
            self.toast(tr_format!("Couldn't save the app's settings: {e}", e = e), false);
        }
    }

    /// A short note in the corner.
    pub fn toast(&mut self, text: impl Into<String>, ok: bool) {
        self.toasts.push(Toast { text: text.into(), ok, at: Instant::now() });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir.join("backups")
    }

    /// Looks at the game every 2 s.
    fn poll(&mut self, ctx: &egui::Context) {
        // An early repaint (e.g. a toast or focus change) consumes the previous timer.
        // Always re-arm it even when the game was checked a moment ago.
        let folder = self.settings.game_folder.trim();
        if let Some((last, _)) = self.last_poll.as_ref().filter(|(_, path)| path == folder) {
            let remaining = Duration::from_secs(2).saturating_sub(last.elapsed());
            if !remaining.is_zero() {
                ctx.request_repaint_after(remaining);
                return;
            }
        }
        self.last_poll = Some((Instant::now(), folder.to_owned()));
        self.game = if folder.is_empty() {
            game::Presence::Closed
        } else {
            self.monitor.poll(std::path::Path::new(folder))
        };
        ctx.request_repaint_after(Duration::from_secs(2));
    }

    fn draw_toasts(&mut self, ctx: &egui::Context) {
        const SHOW: Duration = Duration::from_millis(4500);
        self.toasts.retain(|t| t.at.elapsed() < SHOW);
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        egui::Area::new(egui::Id::new("toasts")).anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-20.0, -20.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            ui.set_max_width(380.0);
            for t in &self.toasts {
                let fade = 1.0 - ((t.at.elapsed().as_secs_f32() - (SHOW.as_secs_f32() - 0.4)) / 0.4).clamp(0.0, 1.0);
                let color = if t.ok { theme::GOOD } else { theme::WARN };
                egui::Frame::new()
                    .fill(theme::RAISED.gamma_multiply(fade))
                    .stroke(egui::Stroke::new(1.0_f32, theme::LINE.gamma_multiply(fade)))
                    .corner_radius(10)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .shadow(egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: egui::Color32::from_black_alpha((90.0 * fade) as u8) })
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            let (r, p) = ui.allocate_painter(egui::vec2(8.0, 18.0), egui::Sense::hover());
                            p.circle_filled(egui::pos2(r.rect.center().x, r.rect.top() + 9.0), 4.0, color.gamma_multiply(fade));
                            ui.add(egui::Label::new(RichText::new(&t.text).color(theme::TEXT.gamma_multiply(fade))).wrap());
                        });
                    });
                ui.add_space(6.0);
            }
        });
    }
}

/// The menu needs only the label on each repaint, even for a preset with many edits.
fn builtin_info(id: &str) -> Option<&'static crate::editor::presets::Preset> {
    let pid = id.strip_prefix("builtin:")?;
    crate::editor::presets::PRESETS.iter().find(|p| p.id == pid)
}

/// The built-in presets, by `builtin:<id>`: (name, text). Default is the shipped truekeys.ini;
/// the others are its edits (editor::presets) applied to it.
pub fn builtin_preset(id: &str) -> Option<(String, String)> {
    let p = builtin_info(id)?;
    let text = if p.id == "default" {
        crate::editor::default_ini().to_string()
    } else {
        let default = crate::editor::doc::Doc::parse(crate::editor::default_ini());
        crate::editor::presets::apply(p.id, &default, &default).ok()?.doc.text()
    };
    Some((tr(p.label).to_string(), text))
}

#[test]
fn built_in_menu_titles_match_the_applied_presets() {
    let scratch = std::env::temp_dir().join(format!("truekeys-preset-names-{}", std::process::id()));
    let mut shared = test_shared(&egui::Context::default(), &scratch);
    for preset in crate::editor::presets::PRESETS {
        let id = format!("builtin:{}", preset.id);
        shared.settings.active_profile.clone_from(&id);
        let (name, _) = builtin_preset(&id).unwrap();
        assert_eq!(shared.active_preset(), Some((id, name, true)));
    }
    assert!(builtin_info("default").is_none());
    assert!(builtin_info("builtin:unknown").is_none());
}

/// A centred column of at most `max_width`, scrolled when it doesn't fit.
pub fn page(ui: &mut egui::Ui, max_width: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let w = ui.available_width().min(max_width);
        let pad = ((ui.available_width() - w) / 2.0).max(0.0);
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            ui.add_space(pad);
            ui.vertical(|ui| {
                ui.set_width(w);
                add(ui);
                ui.add_space(32.0);
            });
        });
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Install,
    Bindings,
    Settings,
}

#[derive(Clone, Copy, PartialEq)]
enum CloseState {
    Open,
    Confirm,
    Saving,
    Approved,
}

pub struct App {
    tab: Tab,
    shared: Shared,
    install: install::InstallTab,
    bindings: bindings::BindingsTab,
    settings: settings::SettingsTab,
    close: CloseState,
    /// Debug builds: `TRUEKEYS_SNAPSHOT=<file.ppm>` saves the window as an image after a moment and
    /// quits (`TRUEKEYS_SNAPSHOT_TAB=install|bindings|settings` picks the tab). For checking the look.
    #[cfg(debug_assertions)]
    snapshot: Option<(PathBuf, u32)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> App {
        theme::apply(&cc.egui_ctx);
        let shared = Shared::new(&cc.egui_ctx);
        // First start: install first. Afterwards the bindings are what people come back for.
        let tab = if shared.settings.game_folder.is_empty() { Tab::Install } else { Tab::Bindings };
        #[allow(unused_mut)]
        let mut app = App {
            tab,
            shared,
            install: install::InstallTab::new(),
            bindings: bindings::BindingsTab::new(),
            settings: settings::SettingsTab::default(),
            close: CloseState::Open,
            #[cfg(debug_assertions)]
            snapshot: std::env::var_os("TRUEKEYS_SNAPSHOT").map(|p| (PathBuf::from(p), 0)),
        };
        #[cfg(debug_assertions)]
        match std::env::var("TRUEKEYS_SNAPSHOT_TAB").as_deref() {
            Ok("install") => app.tab = Tab::Install,
            Ok("bindings") => app.tab = Tab::Bindings,
            Ok("settings") => app.tab = Tab::Settings,
            _ => {}
        }
        app
    }

    #[cfg(debug_assertions)]
    fn snapshot(&mut self, ctx: &egui::Context) {
        let Some((path, frames)) = &mut self.snapshot else { return };
        *frames += 1;
        ctx.request_repaint();
        if *frames == 40 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let shot = ctx.input(|i| i.raw.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        if let Some(img) = shot {
            let mut out = format!("P6\n{} {}\n255\n", img.size[0], img.size[1]).into_bytes();
            for p in &img.pixels {
                out.extend_from_slice(&[p.r(), p.g(), p.b()]);
            }
            let _ = std::fs::write(&*path, out);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            logo::show(ui, logo::Kind::Bar).on_hover_text(format!("truekeys {}", env!("CARGO_PKG_VERSION")));
            ui.add_space(16.0);
            for (tab, name) in [(Tab::Install, tr("Install")), (Tab::Bindings, tr("Bindings")), (Tab::Settings, tr("Settings"))] {
                if tab_button(ui, name, self.tab == tab).clicked() {
                    self.tab = tab;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                if self.tab == Tab::Bindings {
                    self.bindings.top_bar(ui, &mut self.shared);
                    ui.add_space(8.0);
                }
                let folder = !self.shared.settings.game_folder.trim().is_empty();
                if self.shared.game.waiting() {
                    theme::pill(ui, tr("Game running"), theme::WARN)
                        .on_hover_text(tr("Waiting for game updates. This can happen during loading."));
                } else if self.shared.game.running() {
                    theme::pill(ui, tr("Game running"), theme::GOOD).on_hover_text(tr("Saved changes go live in the game within a second."));
                } else if folder {
                    theme::pill(ui, tr("Game closed"), theme::FAINT);
                } else {
                    theme::pill(ui, tr("No game folder"), theme::WARN);
                }
            });
        });
    }
}

impl App {
    /// Closing the window with unsaved bindings asks first: save, discard or keep editing.
    fn close_guard(&mut self, ctx: &egui::Context) {
        // Close sends another close request on the next frame. Only let that
        // through after a confirmed discard or a successful Save and close.
        if self.close == CloseState::Approved {
            return;
        }
        let requested = ctx.input(|i| i.viewport().close_requested());
        if self.close == CloseState::Saving {
            if self.shared.busy() {
                if requested {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                return;
            }
            if self.bindings.saved_for_close(&self.shared) {
                self.close = CloseState::Approved;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            self.close = CloseState::Open;
        }
        if requested && self.bindings.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close = CloseState::Confirm;
        }
        if self.close != CloseState::Confirm {
            return;
        }
        egui::Modal::new(egui::Id::new("confirm-close")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new(tr("Save your changes?")).size(18.0).strong());
            ui.add_space(4.0);
            ui.label(theme::muted(tr("Your bindings have changes that aren't in truekeys.ini yet.")));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.shared.busy(), theme::primary(tr("Save and close"))).clicked() {
                    self.bindings.save(&mut self.shared);
                    self.close = if self.shared.busy() { CloseState::Saving } else { CloseState::Open };
                }
                if ui.button(tr("Close without saving")).clicked() {
                    self.close = CloseState::Approved;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui.button(tr("Keep editing")).clicked() {
                    self.close = CloseState::Open;
                }
            });
        });
    }
}

/// A tab in the top bar: text, with a filled background when selected.
fn tab_button(ui: &mut egui::Ui, text: &str, selected: bool) -> egui::Response {
    let color = if selected { theme::TEXT } else { theme::MUTED };
    let b = egui::Button::new(RichText::new(text).color(color).size(14.0))
        .fill(if selected { theme::CAP } else { egui::Color32::TRANSPARENT })
        .stroke(egui::Stroke::NONE)
        .corner_radius(8)
        .min_size(egui::vec2(0.0, 30.0));
    ui.add(b)
}

impl eframe::App for App {
    /// Debug builds: TRUEKEYS_SNAPSHOT_DRAG=x1,y1,x2,y2 presses at (x1, y1), moves to (x2, y2) and
    /// keeps holding, so the snapshot shows a drag in progress.
    #[cfg(debug_assertions)]
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some((_, frame)) = &self.snapshot else { return };
        // TRUEKEYS_SNAPSHOT_HOVER=x,y: the pointer rests there (no button).
        if let Ok(v) = std::env::var("TRUEKEYS_SNAPSHOT_HOVER") {
            let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if let ([x, y], 10..) = (&n[..], *frame) {
                raw.events.push(egui::Event::PointerMoved(egui::pos2(*x, *y)));
            }
            return;
        }
        // TRUEKEYS_SNAPSHOT_TYPE=x,y,text: click there, select all, type the text, press Enter.
        if let Ok(v) = std::env::var("TRUEKEYS_SNAPSHOT_TYPE") {
            let mut it = v.splitn(3, ',');
            let (Some(x), Some(y), Some(text)) = (it.next().and_then(|x| x.trim().parse::<f32>().ok()), it.next().and_then(|y| y.trim().parse::<f32>().ok()), it.next()) else { return };
            let at = egui::pos2(x, y);
            let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
            match *frame {
                10 => raw.events.push(egui::Event::PointerMoved(at)),
                11 => raw.events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }),
                12 => raw.events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }),
                14 => raw.events.push(key(egui::Key::A, egui::Modifiers::COMMAND)),
                16 => raw.events.push(egui::Event::Text(text.to_string())),
                18 => raw.events.push(key(egui::Key::Enter, egui::Modifiers::NONE)),
                _ => {}
            }
            return;
        }
        let Some(v) = std::env::var("TRUEKEYS_SNAPSHOT_DRAG").ok() else { return };
        let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let [x1, y1, x2, y2] = n[..] else { return };
        let f = *frame as f32;
        let at = |t: f32| egui::pos2(x1 + (x2 - x1) * t, y1 + (y2 - y1) * t);
        let mods = egui::Modifiers::NONE;
        match *frame {
            10 => raw.events.push(egui::Event::PointerMoved(at(0.0))),
            12 => raw.events.push(egui::Event::PointerButton { pos: at(0.0), button: egui::PointerButton::Primary, pressed: true, modifiers: mods }),
            14..=30 => raw.events.push(egui::Event::PointerMoved(at(((f - 14.0) / 16.0).min(1.0)))),
            _ => {}
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(debug_assertions)]
        self.snapshot(ctx);
        self.shared.tick(ctx);
        egui::TopBottomPanel::top("top")
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(12, 10)).stroke(egui::Stroke::new(1.0_f32, theme::LINE)))
            .show(ctx, |ui| self.top_bar(ui));
        // The Bindings tab keeps its file in step even while another tab is open (Settings edits it).
        if self.tab != Tab::Bindings {
            self.bindings.sync(&mut self.shared);
        }
        match self.tab {
            Tab::Bindings => self.bindings.ui(ctx, &mut self.shared),
            Tab::Install => {
                egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ctx, |ui| self.install.ui(ui, &mut self.shared));
            }
            Tab::Settings => {
                let language = self.shared.settings.language;
                let mut req = settings::Requests::default();
                let bindings = &mut self.bindings;
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(theme::BG))
                    .show(ctx, |ui| self.settings.ui(ui, &mut self.shared, |ui, sh| bindings.settings_cards(ui, sh), &mut req));
                if self.shared.settings.language != language { self.bindings.refresh_display(); }
                if req.save_as_profile {
                    self.bindings.ask_save_as();
                    self.tab = Tab::Bindings;
                }
                if let Some((text, _)) = req.open_text {
                    self.bindings.open_text(text);
                }
            }
        }
        if let Some(e) = ctx.data_mut(|d| d.remove_temp::<String>(egui::Id::new("hotkey-error"))) {
            self.shared.toast(e, false);
        }
        self.close_guard(ctx);
        if std::mem::take(&mut self.shared.show_install) {
            self.tab = Tab::Install;
        }
        self.shared.draw_toasts(ctx);
    }
}

#[cfg(test)]
fn test_shared(ctx: &egui::Context, scratch: &std::path::Path) -> Shared {
    Shared {
        data_dir: scratch.to_owned(), settings: data::Settings::default(),
        profiles: Profiles::load(scratch), game: game::Presence::Closed, monitor: game::Monitor::default(),
        last_poll: None, toasts: vec![], hotkeys: None, job: None, check_pending: false, last_outcome: None,
        ini_generation: 0, ctx: ctx.clone(), show_install: false,
    }
}

#[cfg(test)]
mod queued_edits {
    use super::*;
    use crate::core::INI;
    use std::{fs, path::Path};

    const OLD: &str = "[native]\nSpace = JUMP\n";
    const A: &str = "[native]\nQ = JUMP\n";
    const B: &str = "[native]\nF = JUMP\n";

    fn select(s: &mut Shared, folder: &Path) {
        s.settings.game_folder = folder.display().to_string();
        let ctx = s.ctx.clone();
        s.tick(&ctx);
    }

    fn finish(s: &mut Shared) {
        let start = Instant::now();
        let ctx = s.ctx.clone();
        while s.busy() {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
            s.tick(&ctx);
        }
    }

    fn running(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(INI), OLD).unwrap();
        fs::write(dir.join(game::STATUS_FILE), "loads 1\n").unwrap();
    }

    #[test]
    fn returning_to_a_closed_folder_flushes_only_its_own_native_edit() {
        let root = std::env::temp_dir().join(format!("truekeys-two-folders-{}", std::process::id()));
        let (a, b) = (root.join("a"), root.join("b"));
        running(&a);
        running(&b);
        let ctx = egui::Context::default();
        let mut s = test_shared(&ctx, &root);
        select(&mut s, &a);
        s.apply(A.into(), "first", None);
        finish(&mut s);
        assert_eq!(s.pending().as_deref(), Some(A));
        select(&mut s, &b);
        assert!(s.pending().is_none());
        s.apply(B.into(), "second", None);
        finish(&mut s);
        assert_eq!(s.pending().as_deref(), Some(B));
        assert_eq!(fs::read_to_string(a.join(INI)).unwrap(), OLD);
        fs::remove_file(a.join(game::STATUS_FILE)).unwrap();
        // A closed while B was selected, without another save or a same-folder exit.
        select(&mut s, &a);
        assert!(s.busy());
        finish(&mut s);
        assert_eq!(fs::read_to_string(a.join(INI)).unwrap(), A);
        assert!(s.pending().is_none());
        assert_eq!(fs::read_to_string(b.join(INI)).unwrap(), OLD);

        // B's edit survives a restart in A and cannot be applied while B is running.
        let mut reopened = test_shared(&ctx, &root);
        reopened.settings = data::Settings::load(&root);
        reopened.tick(&ctx);
        assert!(!reopened.busy() && reopened.pending().is_none());
        select(&mut reopened, &b);
        assert!(!reopened.busy());
        assert_eq!(reopened.pending().as_deref(), Some(B));
        fs::remove_file(b.join(game::STATUS_FILE)).unwrap();
        reopened.last_poll.as_mut().unwrap().0 -= Duration::from_secs(3);
        reopened.tick(&ctx);
        finish(&mut reopened);
        assert_eq!(fs::read_to_string(b.join(INI)).unwrap(), B);
        assert!(reopened.pending().is_none());
        assert_eq!(fs::read_to_string(a.join(INI)).unwrap(), A);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn returning_while_another_worker_is_busy_retries_after_it_finishes() {
        let root = std::env::temp_dir().join(format!("truekeys-busy-folders-{}", std::process::id()));
        let (a, b) = (root.join("a"), root.join("b"));
        running(&a);
        running(&b);
        let mut s = test_shared(&egui::Context::default(), &root);
        select(&mut s, &a);
        s.apply(A.into(), "first", None);
        finish(&mut s);
        select(&mut s, &b);
        let (tx, rx) = std::sync::mpsc::channel();
        s.job = Some(SaveJob { rx, profile: Some("other".into()), folder: s.settings.game_folder.clone() });
        fs::remove_file(a.join(game::STATUS_FILE)).unwrap();
        select(&mut s, &a);
        assert!(s.busy() && s.pending().is_some());
        tx.send(Outcome { label: "second".into(), ..Outcome::default() }).unwrap();
        finish(&mut s);
        assert_eq!(fs::read_to_string(a.join(INI)).unwrap(), A);
        assert!(s.pending().is_none() && s.settings.active_profile.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_deferred_write_does_not_overwrite_an_external_change_or_recreate_a_removed_ini() {
        for case in ["changed", "removed"] {
            let root = std::env::temp_dir().join(format!("truekeys-queued-{case}-{}", std::process::id()));
            running(&root);
            let mut s = test_shared(&egui::Context::default(), &root);
            select(&mut s, &root);
            s.apply(A.into(), "first", None);
            finish(&mut s);
            let path = root.join(INI);
            if case == "changed" {
                fs::write(&path, B).unwrap();
            } else {
                fs::remove_file(&path).unwrap();
            }
            fs::remove_file(root.join(game::STATUS_FILE)).unwrap();
            s.last_poll.as_mut().unwrap().0 -= Duration::from_secs(3);
            select(&mut s, &root);
            finish(&mut s);
            assert!(s.last_outcome.as_ref().unwrap().error.is_some());
            assert_eq!(s.pending().as_deref(), Some(A));
            assert_eq!(fs::read_to_string(path).ok().as_deref(), (case == "changed").then_some(B));
            fs::remove_dir_all(root).unwrap();
        }
    }
}

#[test]
fn save_finishing_after_exit_rechecks_the_game_and_its_folder() {
    use std::fs;
    let ctx = egui::Context::default();
    for (case, switch, restart) in [("exit", false, false), ("switch", true, false), ("restart", false, true)] {
        let dir = std::env::temp_dir().join(format!("truekeys-late-{case}-{}", std::process::id()));
        let other = dir.join("other");
        fs::create_dir_all(&other).unwrap();
        let mut shared = test_shared(&ctx, &dir);
        shared.settings.game_folder = dir.to_string_lossy().into_owned();
        fs::write(dir.join(crate::core::INI), "").unwrap();
        let status = dir.join(game::STATUS_FILE);
        fs::write(&status, "loads 1\n").unwrap();
        shared.tick(&ctx);
        assert!(shared.game.running());
        let (tx, rx) = std::sync::mpsc::channel();
        shared.job = Some(SaveJob { rx, profile: None, folder: shared.settings.game_folder.clone() });
        fs::remove_file(&status).unwrap();
        if switch {
            shared.settings.game_folder = other.to_string_lossy().into_owned();
        }
        shared.last_poll.as_mut().unwrap().0 -= Duration::from_secs(3);
        shared.tick(&ctx);
        assert!(!shared.game.running() && shared.busy());

        if restart {
            fs::write(&status, "loads 2\n").unwrap();
        }
        let ini = "[native]\nQ = COVER\n";
        tx.send(Outcome {
            staged: Some(ini.into()), staged_base: Some(crate::hash::bytes(b"").unwrap()),
            label: "test".into(), ..Outcome::default()
        }).unwrap();
        shared.tick(&ctx);
        assert_eq!(shared.busy(), !switch && !restart);
        assert_eq!(shared.game.running(), restart);
        let deadline = Instant::now() + Duration::from_secs(5);
        while shared.busy() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
            shared.tick(&ctx);
        }
        if switch {
            // Even after restarting in the other folder, never send it the
            // first game's deferred bindings.
            let mut reopened = test_shared(&ctx, &dir);
            reopened.settings = data::Settings::load(&dir);
            reopened.tick(&ctx);
            assert!(!reopened.busy() && reopened.pending().is_none());
            reopened.settings.game_folder = dir.to_string_lossy().into_owned();
            assert_eq!(reopened.pending().as_deref(), Some(ini));
        }
        assert!(!other.join(crate::core::INI).exists());
        if switch || restart {
            assert_eq!(fs::read_to_string(dir.join(crate::core::INI)).unwrap(), "");
        } else {
            assert_eq!(fs::read_to_string(dir.join(crate::core::INI)).unwrap(), ini);
            assert!(shared.pending().is_none());
        }
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn changing_game_folders_resets_live_status_without_an_exit_notification() {
    use std::fs;
    let ctx = egui::Context::default();
    let scratch = std::env::temp_dir().join(format!("truekeys-switch-folder-{}", std::process::id()));
    let other = scratch.join("other");
    fs::create_dir_all(&other).unwrap();
    fs::write(scratch.join(game::STATUS_FILE), format!("{} 0000000000000001\n", game::LIVE_KEY)).unwrap();
    let mut shared = test_shared(&ctx, &scratch);
    shared.settings.game_folder = scratch.to_string_lossy().into_owned();
    shared.tick(&ctx);
    assert_eq!(shared.game.live(), Some(1));
    shared.settings.game_folder = other.to_string_lossy().into_owned();
    shared.tick(&ctx);
    assert!(!shared.game.running() && shared.toasts.is_empty());
    fs::remove_dir_all(scratch).unwrap();
}

#[cfg(all(windows, test))]
mod language_rendering {
    use super::*;
    fn glyph_text(shape: &egui::Shape, texts: &mut String) {
        match shape {
            egui::Shape::Text(t) => { texts.push_str(t.galley.text()); texts.push('\n'); }
            egui::Shape::Vec(v) => for s in v { glyph_text(s, texts); },
            _ => {}
        }
    }
    // No real game, window, keyboard hook, rendering host or user profile is involved.
    #[test]
    fn all_three_pages_follow_the_language_setting() {
        let ctx = egui::Context::default();
        let fonts = crate::fonts::system().unwrap();
        let has_cjk = fonts.font_data.keys().any(|name| name.starts_with("Chinese:"));
        ctx.set_fonts(fonts);
        let scratch = std::env::temp_dir().join(format!("truekeys-ui-zhcn-{}", std::process::id()));
        std::fs::create_dir(&scratch).unwrap();
        std::fs::write(scratch.join("truekeys.ini"), crate::editor::default_ini()).unwrap();
        let mut shared = test_shared(&ctx, &scratch);
        let mut i = install::InstallTab::new();
        let mut b = bindings::BindingsTab::new();
        let mut s = settings::SettingsTab::default();
        let opts = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1200.0))), ..Default::default() };
        for (lang, expectations) in [
            (crate::i18n::Language::English, ["I use VODKA", "Search actions or keys", "Your presets"]),
            (crate::i18n::Language::SimplifiedChinese, ["我使用 VODKA", "搜索动作或按键", "我的预设"]),
            (crate::i18n::Language::BrazilianPortuguese, ["Instalar o TrueKeys", "Pesquisar ações ou teclas", "Suas predefinições"]),
        ] {
          shared.settings.language = lang;
          crate::i18n::set(lang);
          b.refresh_display();
          for (page, expected) in expectations.iter().enumerate() {
            if page==1 { shared.settings.game_folder=scratch.to_string_lossy().into_owned(); }
            let out=ctx.run(opts.clone(), |ctx| {
                match page {
                    0 => { egui::CentralPanel::default().show(ctx,|ui| i.ui(ui,&mut shared)); }
                    1 => b.ui(ctx,&mut shared),
                    _ => { egui::CentralPanel::default().show(ctx,|ui| s.ui(ui,&mut shared,
                        |ui, sh| b.settings_cards(ui,sh), &mut settings::Requests::default())); }
                }
            });
            let mut texts=String::new();
            for clipped in &out.shapes { glyph_text(&clipped.shape,&mut texts); }
            assert!(texts.contains(*expected), "page {page} missing {expected}: {texts}");
            if page == 2 {
                for name in ["English", "简体中文", "Português (BR, parcial)"] {
                    assert!(texts.contains(name), "missing language switch {name}");
                }
            }
            if lang == crate::i18n::Language::BrazilianPortuguese {
                let labels: &[&str] = match page {
                    0 => &["Pasta do jogo", "Uso o VODKA"],
                    1 => &["Modo cinema", "Abrir fechaduras", "Paraquedas"],
                    _ => &["Idioma", "Desfazer salvamentos rejeitados pelo jogo"],
                };
                for label in labels {
                    assert!(texts.contains(label), "page {page} missing {label}");
                }
            }
            if has_cjk { for ch in texts.chars().filter(|c| ('一'..='龯').contains(c)) {
                for face in [egui::FontId::proportional(15.0),egui::FontId::monospace(15.0)] {
                    assert!(ctx.fonts(|f| f.has_glyph(&face,ch)),"missing {ch}");
                }
            }
        }
        }}
        crate::i18n::set(crate::i18n::Language::English);
        std::fs::remove_file(scratch.join("truekeys.ini")).unwrap();
        std::fs::remove_dir(scratch).unwrap();
    }
}
