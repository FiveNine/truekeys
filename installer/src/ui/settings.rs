//! The Configurações tab: everything that isn't the keyboard, in a few cards: presets and their
//! hotkeys, the game (logging, undoing a rejected save), backups, mouse and timing, and where the
//! bindings start from.

use eframe::egui::{self, Color32, RichText};

use super::{theme, Shared};
use crate::app::{backups, hotkeys, profiles::COLORS};

#[derive(Default)]
pub struct ConfiguraçõesTab {
    /// The profile being renamed, and the name so far.
    renaming: Option<(String, String)>,
    /// The profile waiting for a confirmed delete.
    deleting: Option<String>,
    show_backups: bool,
    /// Linux: whether truekeys is in the app menu (read once, again after a change).
    #[cfg(not(windows))]
    desktop: Option<crate::app::desktop::State>,
}

/// What the Configurações tab asks the Bindings tab to do (it owns the document being edited).
#[derive(Default)]
pub struct Requests {
    /// Save the editor's current text as a new profile with this name.
    pub save_as_profile: bool,
    /// Load this text into the editor (an imported or opened file), with a name for it.
    pub open_text: Option<(String, String)>,
}

impl ConfiguraçõesTab {
    pub fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared, extra: impl FnOnce(&mut egui::Ui, &mut Shared), req: &mut Requests) {
        super::page(ui, 880.0, |ui| {
            ui.label(RichText::new("Configurações").size(22.0).strong());
            ui.label(theme::muted("Predefinições, atalhos de teclado, jogo e cópias de segurança. As teclas são configuradas na aba Controles."));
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
                ui.vertical(|ui| theme::title(ui, "Suas predefinições", Some("Seus próprios conjuntos de controles. Alterne pelo menu Predefinição na aba Controles ou por um atalho durante o jogo.")));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button("Importar…").on_hover_text("Adicionar predefinições compartilhadas (arquivos .ini), adaptadas aos padrões desta versão").clicked() {
                        if let Some(files) = rfd::FileDialog::new().add_filter("truekeys preset", &["ini", "txt"]).pick_files() {
                            let (mut n, mut skipped) = (0, Vec::new());
                            for f in files {
                                let stem = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                                match crate::app::files::read_text(&f).ok_or_else(|| "não foi possível ler".to_string()).and_then(|t| crate::app::share::read(&stem, &t)) {
                                    Ok(i) if shared.profiles.create(&i.name, &i.text).is_ok() => n += 1,
                                    _ => skipped.push(stem),
                                }
                            }
                            shared.register_hotkeys();
                            let mut msg = format!("{n} predefinição(ões) importada(s).", if n == 1 { "" } else { "s" });
                            if !skipped.is_empty() {
                                msg.push_str(&format!(" Não é uma predefinição do truekeys: {}.", skipped.join(", ")));
                            }
                            shared.toast(msg, n > 0);
                        }
                    }
                    if ui.add(theme::primary("Salvar os controles atuais como predefinição")).clicked() {
                        req.save_as_profile = true;
                    }
                });
            });
            ui.add_space(4.0);
            if shared.profiles.list.is_empty() {
                egui::Frame::new().fill(theme::CAP_OFF).corner_radius(8).inner_margin(14).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(theme::muted("Você ainda não tem predefinições próprias. Configure suas teclas na aba Controles e salve-as como uma predefinição."));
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
            theme::row(ui, "Próxima predefinição", Some("Alterna para a próxima predefinição."), |ui| {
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
            theme::row(ui, "Desfazer a última alteração", Some("Restaura o arquivo para como estava antes do último salvamento."), |ui| {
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
            if resp.on_hover_text("Alterar a cor").clicked() {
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
                        theme::pill(ui, "Em uso", theme::ACCENT);
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button(RichText::new("•••").size(11.0).color(theme::MUTED), |ui| {
                    if ui.button("Renomear").clicked() {
                        self.renaming = Some((p.id.clone(), p.name.clone()));
                        ui.close_menu();
                    }
                    if ui.add_enabled(i > 0, egui::Button::new("Mover para cima")).clicked() {
                        let _ = shared.profiles.shift(&p.id, -1);
                        ui.close_menu();
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new("Mover para baixo")).clicked() {
                        let _ = shared.profiles.shift(&p.id, 1);
                        ui.close_menu();
                    }
                    if ui.button("Exportar para compartilhar…").clicked() {
                        ui.close_menu();
                        let text = shared.profiles.text(&p.id);
                        super::bindings::export_dialog(shared, &p.name, text.as_deref());
                    }
                    ui.separator();
                    if ui.add(theme::danger("Excluir")).clicked() {
                        self.deleting = Some(p.id.clone());
                        ui.close_menu();
                    }
                });
                if self.deleting.as_deref() == Some(p.id.as_str()) {
                    if ui.add(theme::danger("Excluir permanentemente")).clicked() {
                        let _ = shared.profiles.remove(&p.id);
                        shared.register_hotkeys();
                        self.deleting = None;
                    }
                    if ui.button("Manter").clicked() {
                        self.deleting = None;
                    }
                    return;
                }
                if ui.add_enabled(!shared.busy(), egui::Button::new("Usar")).on_hover_text("Aplicar esta predefinição no jogo").clicked() {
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
            theme::title(ui, "Este computador", None);
            let note = match state {
                State::Missing => "Adiciona o truekeys ao menu de aplicativos e seu ícone à barra de tarefas: um arquivo .desktop e um ícone em ~/.local/share.",
                State::Current => "Está no menu de aplicativos, com ícone na barra de tarefas. Removerr apaga os dois.",
                State::Outdated => "Desatualizado: o ícone é antigo ou inicia outra cópia do truekeys. Atualizar corrige os dois problemas.",
            };
            theme::row(ui, "Menu de aplicativos e ícone na barra de tarefas", Some(note), |ui| match state {
                State::Missing => {
                    if ui.add(theme::primary("Add")).clicked() {
                        done = Some((desktop::add(), "Adicionado ao menu de aplicativos. Reinicie o truekeys para ver o ícone na barra de tarefas."));
                    }
                }
                State::Current => {
                    if ui.button("Remover").clicked() {
                        done = Some((desktop::remove(), "Removerd from your app menu."));
                    }
                }
                State::Outdated => {
                    if ui.button("Remover").clicked() {
                        done = Some((desktop::remove(), "Removerd from your app menu."));
                    }
                    if ui.add(theme::primary("Update")).clicked() {
                        done = Some((desktop::add(), "Atualizado. Reinicie o truekeys para ver o novo ícone na barra de tarefas."));
                    }
                }
            });
        });
        if let Some((result, ok)) = done {
            match result {
                Ok(()) => shared.toast(ok, true),
                Err(e) => shared.toast(format!("Não foi possível alterar o menu de aplicativos: {e}"), false),
            }
            self.desktop = None;
        }
    }

    fn game(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::title(ui, "Jogo", None);
            let folder = shared.settings.game_folder.clone();
            theme::row(ui, "Jogo folder", Some(if folder.is_empty() { "Ainda não escolhido: veja a aba Instalar." } else { &folder }), |_| {});
            theme::divider(ui);
            let mut rollback = shared.settings.auto_rollback;
            theme::row(ui, "Desfazer um salvamento rejeitado pelo jogo", Some("Se o truekeys encontrar linhas problemáticas em um arquivo novo, restaura o arquivo anterior."), |ui| {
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
            theme::title(ui, "Cópias de segurança", Some("Criadas antes de cada salvamento."));
            let dir = shared.backups_dir();
            let list = backups::list(&dir);
            theme::row(ui, &format!("{} salvos", list.len()), Some(&format!("Os {} mais recentes são mantidos.", shared.settings.backups_keep)), |ui| {
                if ui.button("Abrir pasta").clicked() {
                    let _ = std::fs::create_dir_all(&dir);
                    open_folder(&dir);
                }
                if ui.add_enabled(!list.is_empty(), egui::Button::new(if self.show_backups { "Ocultar" } else { "Restaurar…" })).clicked() {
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
                                if ui.add_enabled(!shared.busy(), egui::Button::new("Restaurar")).clicked()
                                    && backups::is_backup(&dir, &b.path) {
                                        if let Some(text) = crate::app::files::read_text(&b.path) {
                                            shared.apply(text, "Backup", None);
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

/// "3 minutos ago" for a time.
pub fn ago(t: std::time::SystemTime) -> String {
    let s = std::time::SystemTime::now().duration_since(t).map_or(0, |d| d.as_secs());
    let (n, unit) = match s {
        0..=59 => return "Agora mesmo".into(),
        60..=3599 => (s / 60, "minuto"),
        3600..=86_399 => (s / 3600, "hora"),
        _ => (s / 86_400, "dia"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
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
        RichText::new("Pressione as teclas…").color(theme::ACCENT)
    } else if current.is_empty() {
        RichText::new("Definir atalho").color(theme::FAINT)
    } else {
        RichText::new(current).monospace().color(if problem { theme::WARN } else { theme::TEXT })
    };
    let b = egui::Button::new(text).min_size(egui::vec2(120.0, 30.0)).stroke(egui::Stroke::new(1.0_f32, if capturing { theme::ACCENT } else { theme::CAP_EDGE }));
    let resp = ui.add(b).on_hover_text("Clique e pressione as teclas (Esc: cancelar; Backspace: nenhum)");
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
        egui::Key::Backspace | egui::Key::Excluir => Some(String::new()),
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
