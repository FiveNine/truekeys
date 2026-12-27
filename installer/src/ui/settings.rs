//! The Settings tab: everything that isn't the keyboard, in a few cards: presets and their
//! hotkeys, the game (logging, undoing a rejected save), backups, mouse and timing, and where the
//! bindings start from.

use crate::i18n::tr;
use eframe::egui::{self, Color32, RichText};

use super::{theme, Shared};
use crate::app::{backups, hotkeys, profiles::COLORS};

#[derive(Default)]
pub struct SettingsTab {
    /// The profile being renamed, and the name so far.
    renaming: Option<(String, String)>,
    /// The profile waiting for a confirmed delete.
    deleting: Option<String>,
    show_backups: bool,
    /// Linux: whether truekeys is in the app menu (read once, again after a change).
    #[cfg(not(windows))]
    desktop: Option<crate::app::desktop::State>,
}

/// What the Settings tab asks the Bindings tab to do (it owns the document being edited).
#[derive(Default)]
pub struct Requests {
    /// Save the editor's current text as a new profile with this name.
    pub save_as_profile: bool,
    /// Load this text into the editor (an imported or opened file), with a name for it.
    pub open_text: Option<(String, String)>,
}

impl SettingsTab {
    pub fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared, extra: impl FnOnce(&mut egui::Ui, &mut Shared), req: &mut Requests) {
        super::page(ui, 880.0, |ui| {
            ui.label(RichText::new(tr("Settings")).size(22.0).strong());
            ui.label(theme::muted(tr("Presets, hotkeys, the game and backups. Your key bindings are on the Bindings tab.")));
            ui.add_space(12.0);
            theme::card().show(ui, |ui| {
                theme::row(ui, tr("Language"), Some(tr("Choose the installer and binding editor language. This does not change your game or key bindings.")), |ui| {
                    use crate::i18n::{set, Language};
                    let before = shared.settings.language;
                    ui.selectable_value(&mut shared.settings.language, Language::English, "English");
                    ui.selectable_value(&mut shared.settings.language, Language::SimplifiedChinese, "简体中文");
                    ui.selectable_value(&mut shared.settings.language, Language::BrazilianPortuguese, "Português (BR, parcial)");
                    if before != shared.settings.language {
                        set(shared.settings.language);
                        shared.save_settings();
                        ui.ctx().request_repaint();
                    }
                });
            });
            ui.add_space(12.0);
            self.profiles(ui, shared, req);
            ui.add_space(12.0);
            ui.columns(2, |cols| {
                self.game(&mut cols[0], shared);
                self.backups(&mut cols[1], shared);
            });
            ui.add_space(12.0);
            #[cfg(not(windows))]
            {
                self.desktop(ui, shared);
                ui.add_space(12.0);
            }
            extra(ui, shared);
        });
    }

    fn profiles(&mut self, ui: &mut egui::Ui, shared: &mut Shared, req: &mut Requests) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| theme::title(ui, tr("Your presets"), Some(tr("Your own sets of bindings. Switch with the Preset menu on the Bindings tab, or a hotkey while you play."))));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button(tr("Import…")).on_hover_text(tr("Add shared presets (.ini files), brought up to this version's defaults")).clicked() {
                        if let Some(files) = rfd::FileDialog::new().add_filter(tr("truekeys preset"), &["ini", "txt"]).pick_files() {
                            let (mut n, mut skipped) = (0, Vec::new());
                            for f in files {
                                let stem = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                                match crate::app::files::read_checked(&f).map_err(|e| e.to_string()).and_then(|t| crate::app::share::read(&stem, &t)) {
                                    Ok(i) if shared.profiles.create(&i.name, &i.text).is_ok() => n += 1,
                                    _ => skipped.push(stem),
                                }
                            }
                            shared.register_hotkeys();
                            let mut msg = tr_format!("Imported {n} preset{}.", if n == 1 { "" } else { "s" }, n = n);
                            if !skipped.is_empty() {
                                msg.push_str(&tr_format!(" Not a truekeys preset: {}.", skipped.join(", ")));
                            }
                            shared.toast(msg, n > 0);
                        }
                    }
                    if ui.add(theme::primary(tr("Save current bindings as a preset"))).clicked() {
                        req.save_as_profile = true;
                    }
                });
            });
            ui.add_space(4.0);
            if shared.profiles.list.is_empty() {
                egui::Frame::new().fill(theme::CAP_OFF).corner_radius(8).inner_margin(14).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(theme::muted(tr("No presets of your own yet. Set up your keys on the Bindings tab, then save them as a preset.")));
                });
            }
            let ids: Vec<String> = shared.profiles.list.iter().map(|p| p.id.clone()).collect();
            for (i, id) in ids.iter().enumerate() {
                if i > 0 {
                    theme::divider(ui);
                }
                self.profile_row(ui, shared, id, i, ids.len());
            }
            ui.add_space(10.0);
            theme::divider(ui);
            let cycle = shared.settings.cycle_hotkey.clone();
            theme::row(ui, tr("Next preset"), Some(tr("Switches to the preset after the one in use.")), |ui| {
                if let Some(v) = hotkey_field(ui, "cycle", &cycle, shared.hotkey_problem(&cycle).is_some()) {
                    shared.settings.cycle_hotkey = v;
                    shared.save_settings();
                    shared.register_hotkeys();
                }
            });
            if let Some(p) = shared.hotkey_problem(&cycle) {
                ui.label(RichText::new(p).color(theme::WARN).size(12.0));
            }
            let panic = shared.settings.panic_hotkey.clone();
            theme::row(ui, tr("Undo the last change"), Some(tr("Puts back the file as it was before the last save.")), |ui| {
                if let Some(v) = hotkey_field(ui, "panic", &panic, shared.hotkey_problem(&panic).is_some()) {
                    shared.settings.panic_hotkey = v;
                    shared.save_settings();
                    shared.register_hotkeys();
                }
            });
            if let Some(p) = shared.hotkey_problem(&panic) {
                ui.label(RichText::new(p).color(theme::WARN).size(12.0));
            }
        });
    }

    fn profile_row(&mut self, ui: &mut egui::Ui, shared: &mut Shared, id: &str, i: usize, n: usize) {
        let Some(p) = shared.profiles.get(id).cloned() else { return };
        let active = shared.settings.active_profile == p.id;
        let color = Color32::from_rgb(p.color[0], p.color[1], p.color[2]);
        ui.horizontal(|ui| {
            // Colour: click for the next one.
            let (r, resp) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::click());
            ui.painter().circle_filled(r.center(), 6.0, color);
            if resp.on_hover_text(tr("Change the colour")).clicked() {
                let next = COLORS[(COLORS.iter().position(|c| *c == p.color).unwrap_or(0) + 1) % COLORS.len()];
                let _ = shared.profiles.set_color(&p.id, next);
            }
            match &mut self.renaming {
                Some((rid, name)) if *rid == p.id => {
                    let edit = ui.add(egui::TextEdit::singleline(name).desired_width(220.0));
                    edit.request_focus();
                    if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let name = name.clone();
                        let _ = shared.profiles.rename(&p.id, &name);
                        self.renaming = None;
                    }
                }
                _ => {
                    ui.label(RichText::new(&p.name).color(theme::TEXT).size(15.0));
                    if active {
                        theme::pill(ui, tr("In use"), theme::ACCENT);
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button(RichText::new("•••").size(11.0).color(theme::MUTED), |ui| {
                    if ui.button(tr("Rename")).clicked() {
                        self.renaming = Some((p.id.clone(), p.name.clone()));
                        ui.close_menu();
                    }
                    if ui.add_enabled(i > 0, egui::Button::new(tr("Move up"))).clicked() {
                        let _ = shared.profiles.shift(&p.id, -1);
                        ui.close_menu();
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new(tr("Move down"))).clicked() {
                        let _ = shared.profiles.shift(&p.id, 1);
                        ui.close_menu();
                    }
                    if ui.button(tr("Export to share…")).clicked() {
                        ui.close_menu();
                        let text = shared.profiles.text(&p.id);
                        super::bindings::export_dialog(shared, &p.name, text.as_deref());
                    }
                    ui.separator();
                    if ui.add(theme::danger(tr("Delete"))).clicked() {
                        self.deleting = Some(p.id.clone());
                        ui.close_menu();
                    }
                });
                if self.deleting.as_deref() == Some(p.id.as_str()) {
                    if ui.add(theme::danger(tr("Delete for good"))).clicked() {
                        let _ = shared.profiles.remove(&p.id);
                        shared.register_hotkeys();
                        self.deleting = None;
                    }
                    if ui.button(tr("Keep")).clicked() {
                        self.deleting = None;
                    }
                    return;
                }
                if ui.add_enabled(!shared.busy(), egui::Button::new(tr("Use"))).on_hover_text(tr("Put this preset in the game")).clicked() {
                    shared.apply_profile(&p.id);
                }
                if let Some(v) = hotkey_field(ui, &p.id, &p.hotkey, shared.hotkey_problem(&p.hotkey).is_some()) {
                    let _ = shared.profiles.set_hotkey(&p.id, &v);
                    shared.register_hotkeys();
                }
                if let Some(problem) = shared.hotkey_problem(&p.hotkey) {
                    ui.label(RichText::new(problem).color(theme::WARN).size(12.0));
                }
            });
        });
    }

    /// Linux: the app menu entry, which also gives the window its taskbar icon on Wayland.
    #[cfg(not(windows))]
    fn desktop(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        use crate::app::desktop::{self, State};
        let state = self.desktop.get_or_insert_with(desktop::state).clone();
        let mut done: Option<(Result<(), String>, &str)> = None;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::title(ui, tr("This computer"), None);
            let note = match state {
                State::Missing => tr("Puts truekeys in your app menu and its icon in the taskbar: a .desktop file and icon in ~/.local/share."),
                State::Current => tr("In your app menu, with its icon in the taskbar. Remove takes both away again."),
                State::Outdated => tr("Out of date: an older icon, or it starts another copy of truekeys. Update fixes both."),
            };
            theme::row(ui, tr("App menu and taskbar icon"), Some(note), |ui| match state {
                State::Missing => {
                    if ui.add(theme::primary(tr("Add"))).clicked() {
                        done = Some((desktop::add(), tr("Added to your app menu. Restart truekeys to see its icon in the taskbar.")));
                    }
                }
                State::Current => {
                    if ui.button(tr("Remove")).clicked() {
                        done = Some((desktop::remove(), tr("Removed from your app menu.")));
                    }
                }
                State::Outdated => {
                    if ui.button(tr("Remove")).clicked() {
                        done = Some((desktop::remove(), tr("Removed from your app menu.")));
                    }
                    if ui.add(theme::primary(tr("Update"))).clicked() {
                        done = Some((desktop::add(), tr("Updated. Restart truekeys to see the new icon in the taskbar.")));
                    }
                }
            });
        });
        if let Some((result, ok)) = done {
            match result {
                Ok(()) => shared.toast(ok, true),
                Err(e) => shared.toast(tr_format!("Couldn't change the app menu: {e}", e = e), false),
            }
            self.desktop = None;
        }
    }

    fn game(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::title(ui, tr("Game"), None);
            let folder = shared.settings.game_folder.clone();
            theme::row(ui, tr("Game folder"), Some(if folder.is_empty() { tr("Not chosen yet: see the Install tab.") } else { &folder }), |_| {});
            theme::divider(ui);
            let mut rollback = shared.settings.auto_rollback;
            theme::row(ui, tr("Undo a save the game rejects"), Some(tr("If truekeys finds problem lines in a new file, put the old one back.")), |ui| {
                if theme::toggle(ui, &mut rollback).changed() {
                    shared.settings.auto_rollback = rollback;
                    shared.save_settings();
                }
            });
        });
    }

    fn backups(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::title(ui, tr("Backups"), Some(tr("Taken before every save.")));
            let dir = shared.backups_dir();
            let list = backups::list(&dir);
            theme::row(ui, &tr_format!("{} saved", list.len()), Some(&tr_format!("The newest {} are kept.", shared.settings.backups_keep)), |ui| {
                if ui.button(tr("Open folder")).clicked() {
                    let _ = std::fs::create_dir_all(&dir);
                    open_folder(&dir);
                }
                if ui.add_enabled(!list.is_empty(), egui::Button::new(if self.show_backups { tr("Hide") } else { tr("Restore…") })).clicked() {
                    self.show_backups = !self.show_backups;
                }
            });
            if self.show_backups {
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for b in list.iter().take(30) {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(ago(b.modified)).color(theme::TEXT));
                            let label = b.name.trim_start_matches("truekeys.ini.").trim_end_matches(".bak");
                            let what = label.split_once('-').and_then(|(_, r)| r.split_once('-')).map(|(_, r)| r.replace('_', " ")).unwrap_or_default();
                            ui.label(RichText::new(what).color(theme::FAINT).size(12.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_enabled(!shared.busy(), egui::Button::new(tr("Restore"))).clicked()
                                    && backups::is_backup(&dir, &b.path) {
                                        match crate::app::files::read_checked(&b.path) {
                                            Ok(text) => shared.apply(text, tr("Backup"), None),
                                            Err(e) => shared.toast(tr_format!("Couldn't read the backup ({e}).", e = e), false),
                                        }
                                    }
                            });
                        });
                    }
                });
            }
        });
    }
}

/// "3 minutes ago" for a time.
pub fn ago(t: std::time::SystemTime) -> String {
    let s = std::time::SystemTime::now().duration_since(t).map_or(0, |d| d.as_secs());
    let (n, unit) = match s {
        0..=59 => return tr("Just now").into(),
        60..=3599 => (s / 60, tr("minute")),
        3600..=86_399 => (s / 3600, tr("hour")),
        _ => (s / 86_400, tr("day")),
    };
    tr_format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" }, n = n, unit = unit)
}

fn open_folder(dir: &std::path::Path) {
    #[cfg(windows)]
    let cmd = "explorer";
    #[cfg(not(windows))]
    let cmd = "xdg-open";
    let _ = std::process::Command::new(cmd).arg(dir).spawn();
}

/// A hotkey box: shows the hotkey; click it, then press the keys. Esc cancels, Backspace clears.
/// Returns the new hotkey text when it changed ("" when cleared).
pub fn hotkey_field(ui: &mut egui::Ui, id: &str, current: &str, problem: bool) -> Option<String> {
    let mem_id = egui::Id::new(("hotkey-capture", id));
    let capturing = ui.memory(|m| m.data.get_temp::<bool>(mem_id).unwrap_or(false));
    let text = if capturing {
        RichText::new(tr("Press keys…")).color(theme::ACCENT)
    } else if current.is_empty() {
        RichText::new(tr("Set hotkey")).color(theme::FAINT)
    } else {
        RichText::new(current).monospace().color(if problem { theme::WARN } else { theme::TEXT })
    };
    let b = egui::Button::new(text).min_size(egui::vec2(120.0, 30.0)).stroke(egui::Stroke::new(1.0_f32, if capturing { theme::ACCENT } else { theme::CAP_EDGE }));
    let resp = ui.add(b).on_hover_text(tr("Click, then press the keys (Esc: cancel, Backspace: none)"));
    if resp.clicked() {
        ui.memory_mut(|m| m.data.insert_temp(mem_id, !capturing));
    }
    if !capturing {
        return None;
    }
    if resp.clicked_elsewhere() {
        ui.memory_mut(|m| m.data.insert_temp(mem_id, false));
        return None;
    }
    let pressed = ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
            _ => None,
        })
    });
    let (key, mods) = pressed?;
    ui.memory_mut(|m| m.data.insert_temp(mem_id, false));
    match key {
        egui::Key::Escape => None,
        egui::Key::Backspace | egui::Key::Delete => Some(String::new()),
        k => {
            let mut parts = Vec::new();
            if mods.ctrl {
                parts.push("Ctrl");
            }
            if mods.alt {
                parts.push("Alt");
            }
            if mods.shift {
                parts.push("Shift");
            }
            parts.push(k.name());
            match hotkeys::normalize(&parts.join("+")) {
                Ok(n) => Some(n),
                Err(e) => {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("hotkey-error"), e));
                    None
                }
            }
        }
    }
}
