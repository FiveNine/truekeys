//! The Bindings tab: player states in a sidebar, the keyboard and mouse in the middle (each key
//! shows what it does in the chosen state), and a drawer at the bottom with the selected key's
//! functions, the file's issues and its changes. Click a function's "Change", then press the new
//! key; drag a key onto another to swap them. Salvar writes the game's truekeys.ini (safely, see
//! app::engine).

use std::collections::BTreeMap;
use std::time::SystemTime;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use super::{theme, Shared};
use crate::editor::doc::{self, Doc};
use crate::editor::keys::{self, key_label};
use crate::editor::labels::Category;
use crate::editor::model::{self, Model, State, View, WarnKind, Warning, STATES};
use crate::editor::ops::AddTo;
use crate::app::share;
use crate::editor::{actions, layout, ops, presets};

/// The file being edited and its history.
struct Editor {
    doc: Doc,
    text: String,
    model: Model,
    warnings: Vec<Warning>,
    /// The game's truekeys.ini as last read or saved (unsaved changes are the difference).
    base: String,
    /// When the game's file was last read, to notice changes made outside the app.
    stamp: Option<SystemTime>,
    undo: Vec<String>,
    redo: Vec<String>,
    default_model: Model,
    /// Cached views: (state id) -> (view of this file, view of the default).
    views: BTreeMap<&'static str, (View, View)>,
}

impl Editor {
    fn new(text: String, stamp: Option<SystemTime>) -> Editor {
        let doc = Doc::parse(&text);
        let model = Model::build(&doc);
        let warnings = model::warnings(&model);
        let default_model = Model::build(&Doc::parse(crate::editor::default_ini()));
        Editor { doc, model, warnings, base: text.clone(), text, stamp, undo: Vec::new(), redo: Vec::new(), default_model, views: BTreeMap::new() }
    }

    fn dirty(&self) -> bool {
        self.text != self.base
    }

    /// Replaces the text (one undo step).
    fn set_text(&mut self, text: String) {
        if text == self.text {
            return;
        }
        self.undo.push(std::mem::replace(&mut self.text, text));
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.doc = Doc::parse(&self.text);
        self.model = Model::build(&self.doc);
        self.warnings = model::warnings(&self.model);
        self.views.clear();
    }

    fn undo(&mut self) {
        if let Some(t) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.text, t));
            self.rebuild();
        }
    }

    fn redo(&mut self) {
        if let Some(t) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.text, t));
            self.rebuild();
        }
    }

    fn views(&mut self, state: &'static State) -> &(View, View) {
        if !self.views.contains_key(state.id) {
            let v = model::state_view(&self.model, state);
            let d = model::state_view(&self.default_model, state);
            self.views.insert(state.id, (v, d));
        }
        &self.views[state.id]
    }

    /// Runs an edit; its notes become toasts.
    fn edit(&mut self, shared: &mut Shared, f: impl FnOnce(&Doc) -> Result<(Doc, Vec<String>), String>) {
        match f(&self.doc) {
            Ok((d, notes)) => {
                for n in notes {
                    shared.toast(n, true);
                }
                self.set_text(d.text());
            }
            Err(e) => shared.toast(e, false),
        }
    }
}

/// The "Add an action" dialog: for which key, the search so far, where the action goes.
struct Picker {
    key: String,
    query: String,
    to: AddTo,
    unnamed: bool,
    focus: bool,
}

/// The dragged keycap's picture, drawn under the pointer while a key is dragged.
#[derive(Clone)]
struct Ghost {
    cap: String,
    label: String,
    color: Color32,
    size: Vec2,
    /// Where on the key it was grabbed.
    grab: Vec2,
}

#[derive(Clone, Copy, PartialEq)]
enum Drawer {
    Tecla,
    Problemas,
    Changes,
}

/// Waiting for a key press.
#[derive(Clone)]
enum Capture {
    /// The new key for one thing `from` does (a row of the key panel).
    Row { row: model::Row, from: String },
    /// Everything `from` does here moves to the new key.
    WholeTecla { from: String },
}

pub struct BindingsTab {
    ed: Option<Editor>,
    load_error: Option<String>,
    loaded_folder: String,
    loaded_generation: u64,
    state: &'static State,
    selected: Option<String>,
    search: String,
    drawer: Drawer,
    drawer_open: bool,
    capture: Option<Capture>,
    /// Modifiers held during a capture with no other key yet (a modifier alone is the key).
    capture_mods: egui::Modifiers,
    /// Rows of the key panel shown opened (a group's or the controller button's actions).
    expanded: std::collections::BTreeSet<String>,
    /// The key panel row under the pointer (last frame): only it shows its buttons.
    hover_row: Option<String>,
    /// Tecla being dragged on the board, and its picture following the pointer.
    drag: Option<String>,
    ghost: Option<Ghost>,
    picker: Option<Picker>,
    /// "Salvar como nova predefinição": the name so far.
    save_as: Option<String>,
    /// A preset to switch to once unsaved changes are dealt with.
    switch_to: Option<String>,
    /// A shared preset being imported: what it is, and the name it will get.
    import: Option<(share::Incoming, String)>,
    show_numpad: bool,
    /// The default file's text (for the Changes view).
    changes_vs_default: bool,
    /// The file changed outside the app while there were unsaved changes here.
    outside_change: bool,
}

impl BindingsTab {
    pub fn new() -> Self {
        #[allow(unused_mut)]
        let mut t = BindingsTab {
            ed: None,
            load_error: None,
            loaded_folder: String::new(),
            loaded_generation: u64::MAX,
            state: &STATES[0],
            selected: None,
            search: String::new(),
            drawer: Drawer::Tecla,
            drawer_open: true,
            capture: None,
            capture_mods: egui::Modifiers::NONE,
            expanded: Default::default(),
            hover_row: None,
            drag: None,
            ghost: None,
            picker: None,
            save_as: None,
            switch_to: None,
            import: None,
            show_numpad: false,
            changes_vs_default: false,
            outside_change: false,
        };
        // Debug builds, for snapshots: TRUEKEYS_SNAPSHOT_STATE=<state id>, TRUEKEYS_SNAPSHOT_KEY=<key>.
        #[cfg(debug_assertions)]
        {
            if let Some(s) = std::env::var("TRUEKEYS_SNAPSHOT_STATE").ok().and_then(|s| model::state(&s)) {
                t.state = s;
            }
            t.selected = std::env::var("TRUEKEYS_SNAPSHOT_KEY").ok();
            match std::env::var("TRUEKEYS_SNAPSHOT_DRAWER").as_deref() {
                Ok("issues") => t.drawer = Drawer::Problemas,
                Ok("changes") => t.drawer = Drawer::Changes,
                _ => {}
            }
            // TRUEKEYS_SNAPSHOT_OPEN=<row number>: that row of the key panel opened.
            if let (Ok(n), Some(k)) = (std::env::var("TRUEKEYS_SNAPSHOT_OPEN"), t.selected.clone()) {
                t.expanded.insert(format!("{}|{k}|{n}", t.state.id));
            }
            if let (Ok(q), Some(k)) = (std::env::var("TRUEKEYS_SNAPSHOT_PICKER"), t.selected.clone()) {
                t.picker = Some(Picker { key: k, query: q, to: AddTo::Section, unnamed: false, focus: false });
            }
            // TRUEKEYS_SNAPSHOT_IMPORT=<file>: the import dialog for that file.
            if let Some(i) = std::env::var("TRUEKEYS_SNAPSHOT_IMPORT").ok().and_then(|f| {
                let p = std::path::PathBuf::from(f);
                share::read(&p.file_stem()?.to_string_lossy(), &crate::app::files::read_text(&p)?).ok()
            }) {
                let name = i.name.clone();
                t.import = Some((i, name));
            }
            if std::env::var("TRUEKEYS_SNAPSHOT_SAVEAS").is_ok() {
                t.save_as = Some("Driving".into());
            }
            if let (Ok(_), Some(k)) = (std::env::var("TRUEKEYS_SNAPSHOT_CAPTURE"), t.selected.clone()) {
                t.capture = Some(Capture::WholeTecla { from: k });
            }
        }
        t
    }

    pub fn dirty(&self) -> bool {
        self.ed.as_ref().is_some_and(Editor::dirty)
    }

    /// Keeps the editor in step with the game's truekeys.ini: loads it, reloads it after a save or
    /// a profile switch, and notices outside changes.
    pub fn sync(&mut self, shared: &mut Shared) {
        let folder = shared.settings.game_folder.trim().to_string();
        let Some(path) = shared.settings.ini_path() else {
            self.ed = None;
            self.load_error = None;
            return;
        };
        let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let reload = folder != self.loaded_folder || shared.ini_generation != self.loaded_generation || self.ed.is_none();
        if reload {
            let saved_ours = folder == self.loaded_folder && self.ed.is_some();
            self.loaded_folder = folder;
            self.loaded_generation = shared.ini_generation;
            match crate::app::files::read_text(&path) {
                Some(text) => {
                    // After our own save: keep the history, take the file as the new base.
                    if let (true, Some(ed)) = (saved_ours, self.ed.as_mut()) {
                        if !ed.dirty() || ed.text == text {
                            ed.base = text.clone();
                            if ed.text != text {
                                ed.text = text;
                                ed.rebuild();
                            }
                            ed.stamp = stamp;
                            self.load_error = None;
                            return;
                        }
                        ed.base = text;
                        ed.stamp = stamp;
                        return;
                    }
                    self.ed = Some(Editor::new(text, stamp));
                    self.load_error = None;
                    // Debug builds, for snapshots: TRUEKEYS_SNAPSHOT_SWAP=<a>,<b> swaps two keys on foot.
                    #[cfg(debug_assertions)]
                    if let Some((a, b)) = std::env::var("TRUEKEYS_SNAPSHOT_SWAP").ok().and_then(|v| v.split_once(',').map(|(a, b)| (a.to_string(), b.to_string()))) {
                        if let Some(ed) = self.ed.as_mut() {
                            ed.edit(shared, |d| ops::swap_keys(d, "foot", &a, &b));
                        }
                    }
                }
                None => {
                    self.ed = None;
                    self.load_error = Some(if path.parent().is_some_and(|p| p.is_dir()) {
                        "Ainda não existe truekeys.ini na pasta do jogo. Instale o truekeys (aba Instalar) ou inicie o jogo uma vez: o truekeys criará o arquivo padrão.".into()
                    } else {
                        "Não foi possível acessar a pasta do jogo. Selecione-a novamente na aba Instalar.".into()
                    });
                }
            }
            return;
        }
        // Alterado outside the app (an editor, the game writing its default, another tool)?
        if let Some(ed) = self.ed.as_mut() {
            if stamp.is_some() && stamp != ed.stamp {
                ed.stamp = stamp;
                if let Some(text) = crate::app::files::read_text(&path) {
                    if text != ed.base {
                        if ed.dirty() {
                            ed.base = text;
                            self.outside_change = true;
                        } else {
                            ed.base = text.clone();
                            ed.set_text(text);
                            ed.undo.clear();
                            shared.toast("O arquivo truekeys.ini foi alterado fora do aplicativo: o novo arquivo foi carregado.", true);
                        }
                    }
                }
            }
        }
    }

    /// Loads text into the editor as unsaved changes (an opened file, a profile to edit).
    pub fn open_text(&mut self, text: String) {
        if let Some(ed) = self.ed.as_mut() {
            ed.set_text(text);
        }
    }

    /// Writes the bindings to the game, and to the preset in use when it is one of yours.
    pub fn save(&mut self, shared: &mut Shared) {
        let Some(ed) = &self.ed else { return };
        match shared.active_preset() {
            Some((id, name, false)) => {
                if let Err(e) = shared.profiles.write_text(&id, &ed.text) {
                    shared.toast(format!("Não foi possível atualizar a predefinição {name}: {e}"), false);
                }
                shared.apply(ed.text.clone(), &name, Some(id));
            }
            _ => shared.apply(ed.text.clone(), "Bindings", None),
        }
    }

    /// Opens "Salvar como nova predefinição".
    pub fn ask_save_as(&mut self) {
        self.save_as = Some(String::new());
    }

    /// The Predefinição menu: your presets, the built-in ones, save as new, manage.
    fn preset_menu(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let active = shared.active_preset();
        let dirty = self.dirty();
        let edited = |name: &str| if dirty { format!("{name} (edited)") } else { name.to_string() };
        let shown = match &active {
            Some((_, name, _)) => edited(name),
            None => "Nenhuma predefinição".to_string(),
        };
        let active_id = active.as_ref().map(|a| a.0.clone()).unwrap_or_default();
        let mut pick: Option<String> = None;
        egui::ComboBox::from_id_salt("preset-menu").width(230.0).height(420.0).selected_text(RichText::new(shown).color(theme::TEXT)).show_ui(ui, |ui| {
            ui.label(RichText::new("SUAS PREDEFINIÇÕES").size(11.0).color(theme::FAINT));
            if shared.profiles.list.is_empty() {
                ui.label(theme::muted("Nenhuma por enquanto"));
            }
            for p in shared.profiles.list.clone() {
                let text = if p.hotkey.is_empty() { p.name.clone() } else { format!("{}    {}", p.name, p.hotkey) };
                if ui.selectable_label(active_id == p.id, text).clicked() {
                    pick = Some(p.id.clone());
                }
            }
            ui.separator();
            ui.label(RichText::new("INCLUÍDAS").size(11.0).color(theme::FAINT));
            for p in presets::PRESETS {
                let id = format!("builtin:{}", p.id);
                if ui.selectable_label(active_id == id, p.label).on_hover_text(p.description).clicked() {
                    pick = Some(id);
                }
            }
            ui.separator();
            if ui.selectable_label(false, "Salvar como nova predefinição…").clicked() {
                self.save_as = Some(String::new());
            }
            ui.separator();
            if ui.selectable_label(false, "Importar predefinição…").on_hover_text("Adicione uma predefinição compartilhada por alguém (arquivo .ini). Você também pode arrastar o arquivo para esta janela.").clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter("truekeys preset", &["ini", "txt"]).pick_file() {
                    self.open_import(&path, shared);
                }
            }
            if ui.selectable_label(false, "Exportar para compartilhar…").on_hover_text("Salve os controles exibidos aqui em um arquivo para compartilhar. Qualquer pessoa pode importá-lo em qualquer versão do truekeys.").clicked() {
                export_dialog(shared, active.as_ref().map_or("Meus controles do truekeys", |a| a.1.as_str()), self.ed.as_ref().map(|e| e.text.as_str()));
            }
        });
        if let Some(id) = pick.filter(|id| *id != active_id || dirty) {
            if dirty {
                self.switch_to = Some(id);
            } else {
                shared.apply_profile(&id);
            }
        }
    }

    /// Reads a shared preset file and opens the import dialog for it.
    pub fn open_import(&mut self, path: &std::path::Path, shared: &mut Shared) {
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let Some(raw) = crate::app::files::read_text(path) else {
            shared.toast(format!("Não foi possível ler {}.", path.display()), false);
            return;
        };
        match share::read(&stem, &raw) {
            Ok(i) => {
                let name = i.name.clone();
                self.import = Some((i, name));
            }
            Err(e) => shared.toast(e, false),
        }
    }

    /// The import dialog: what the shared preset is and changes, then add it (and use it).
    fn import_dialog(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        let Some((inc, name)) = self.import.as_mut() else { return };
        let mut done: Option<bool> = None; // Some(use it)
        let mut cancel = false;
        let m = egui::Modal::new(egui::Id::new("import")).frame(egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0_f32, theme::LINE)).corner_radius(14).inner_margin(20)).show(ctx, |ui| {
            ui.set_width(540.0);
            ui.label(RichText::new("Importar uma predefinição").size(18.0).strong());
            let made = match (&inc.made_with, &inc.from) {
                (Some(v), _) if v == share::VERSION => format!("Criada com o truekeys {v}, esta versão."),
                (Some(v), _) => format!("Criada com o truekeys {v}. Adaptada aos padrões desta versão: as alterações próprias foram mantidas e as correções padrão mais recentes foram incluídas."),
                (None, Some(_)) => "Criada com uma versão anterior do truekeys. Adaptada aos padrões desta versão: as alterações próprias foram mantidas e as correções padrão mais recentes foram incluídas.".to_string(),
                (None, None) => "Baseada nos padrões desta versão.".to_string(),
            };
            ui.label(theme::muted(made));
            ui.add_space(10.0);
            ui.label(RichText::new("Nome").color(theme::MUTED).size(13.0));
            ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY).margin(egui::vec2(10.0, 8.0)));
            ui.add_space(10.0);
            let n = inc.changed_keys();
            ui.label(RichText::new(if n == 0 { "Alterações: nenhuma; estes são os controles padrão".to_string() } else { format!("Alterações em relação aos controles padrão: {n} tecla(s)", if n == 1 { "" } else { "s" }) }).color(theme::TEXT).size(14.0));
            if n > 0 {
                egui::Frame::new().fill(theme::RAISED).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for (section, keys) in &inc.changes {
                            let mut job = egui::text::LayoutJob::default();
                            let font = egui::FontId::proportional(13.0);
                            job.append(&section_label(section), 0.0, egui::TextFormat::simple(font.clone(), theme::MUTED));
                            let names: Vec<String> = keys.iter().map(|k| key_label(k)).collect();
                            job.append(&names.join(", "), 8.0, egui::TextFormat::simple(font, theme::TEXT));
                            job.wrap.max_width = ui.available_width();
                            ui.label(job);
                        }
                    });
                });
            }
            if !inc.problems.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(format!("O truekeys irá ignorar {} linha(s):", inc.problems.len(), if inc.problems.len() == 1 { "" } else { "s" })).color(theme::WARN).size(13.0));
                for p in inc.problems.iter().take(4) {
                    ui.label(RichText::new(p).color(theme::MUTED).size(12.5));
                }
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let ok = !name.trim().is_empty() && !shared.busy();
                if ui.add_enabled(ok, theme::primary("Adicionar e usar")).on_hover_text("Adicione às suas predefinições e aplique no jogo").clicked() {
                    done = Some(true);
                }
                if ui.add_enabled(!name.trim().is_empty(), egui::Button::new("Adicionar às minhas predefinições")).clicked() {
                    done = Some(false);
                }
                if ui.button("Cancelar").clicked() {
                    cancel = true;
                }
            });
        });
        if m.should_close() {
            cancel = true;
        }
        if cancel {
            self.import = None;
            return;
        }
        let Some(use_it) = done else { return };
        let (inc, name) = self.import.take().unwrap();
        match shared.profiles.create(name.trim(), &inc.text) {
            Ok(p) => {
                shared.register_hotkeys();
                if !use_it {
                    shared.toast(format!("{} foi adicionada às suas predefinições.", p.name), true);
                } else if self.dirty() {
                    // Alterações não salvas here: ask first, as switching presets does.
                    self.switch_to = Some(p.id);
                } else {
                    shared.apply_profile(&p.id);
                }
            }
            Err(e) => shared.toast(format!("Não foi possível adicionar a predefinição: {e}"), false),
        }
    }

    /// The dialogs of the Predefinição menu: a name for a new preset; switching with unsaved changes.
    fn preset_dialogs(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        if let Some(name) = self.save_as.as_mut() {
            let mut done = None;
            let m = egui::Modal::new(egui::Id::new("save-as")).frame(egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0_f32, theme::LINE)).corner_radius(14).inner_margin(20)).show(ctx, |ui| {
                ui.set_width(400.0);
                ui.label(RichText::new("Salvar como nova predefinição").size(18.0).strong());
                ui.label(theme::muted("Seus controles atuais serão salvos como uma predefinição própria e também aplicados ao jogo."));
                ui.add_space(10.0);
                let r = ui.add(egui::TextEdit::singleline(name).hint_text("Direção, Canhoto, Meus controles…").desired_width(f32::INFINITY).margin(egui::vec2(10.0, 8.0)));
                r.request_focus();
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let ok = !name.trim().is_empty();
                    if ui.add_enabled(ok, theme::primary("Salvar predefinição")).clicked() || (ok && ui.input(|i| i.key_pressed(egui::Tecla::Enter))) {
                        done = Some(true);
                    }
                    if ui.button("Cancelar").clicked() {
                        done = Some(false);
                    }
                });
            });
            if m.should_close() {
                done = Some(false);
            }
            match done {
                Some(true) => {
                    let name = name.trim().to_string();
                    self.save_as = None;
                    if let Some(ed) = &self.ed {
                        match shared.profiles.create(&name, &ed.text) {
                            Ok(p) => {
                                shared.register_hotkeys();
                                shared.apply(ed.text.clone(), &p.name, Some(p.id));
                            }
                            Err(e) => shared.toast(format!("Não foi possível salvar a predefinição: {e}"), false),
                        }
                    }
                }
                Some(false) => self.save_as = None,
                None => {}
            }
        }
        if let Some(id) = self.switch_to.clone() {
            let mut done = None;
            let m = egui::Modal::new(egui::Id::new("switch")).frame(egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0_f32, theme::LINE)).corner_radius(14).inner_margin(20)).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new("Trocar de predefinição?").size(18.0).strong());
                ui.label(theme::muted("Seus controles têm alterações não salvas. Ao trocar, a outra predefinição será aplicada e essas alterações serão descartadas."));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::primary("Trocar e descartar alterações")).clicked() {
                        done = Some(true);
                    }
                    if ui.button("Continuar editando").clicked() {
                        done = Some(false);
                    }
                });
            });
            if m.should_close() {
                done = Some(false);
            }
            match done {
                Some(true) => {
                    self.switch_to = None;
                    if let Some(ed) = self.ed.as_mut() {
                        let base = ed.base.clone();
                        ed.set_text(base);
                    }
                    shared.apply_profile(&id);
                }
                Some(false) => self.switch_to = None,
                None => {}
            }
        }
    }

    /// The top bar's part while this tab is open: undo, redo, save.
    pub fn top_bar(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let Some(ed) = self.ed.as_mut() else { return };
        let dirty = ed.dirty();
        let save = ui.add_enabled(dirty && !shared.busy(), theme::primary(if shared.busy() { "Salvando…" } else { "Salvar" })).on_hover_text("Grava truekeys.ini (Ctrl+S). Um backup é criado antes.");
        if ui.add_enabled(!ed.redo.is_empty(), egui::Button::new("Refazer")).on_hover_text("Ctrl+Y").clicked() {
            ed.redo();
        }
        if ui.add_enabled(!ed.undo.is_empty(), egui::Button::new("Desfazer")).on_hover_text("Ctrl+Z").clicked() {
            ed.undo();
        }
        if dirty {
            ui.label(RichText::new("Alterações não salvas").color(theme::WARN).size(13.0));
        }
        if save.clicked() {
            self.save(shared);
        }
        ui.add_space(6.0);
        self.preset_menu(ui, shared);
        ui.label(RichText::new("Predefinição").color(theme::FAINT).size(13.0));
    }

    pub fn ui(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        self.sync(shared);
        self.shortcuts(ctx, shared);
        if self.ed.is_none() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ctx, |ui| {
                super::page(ui, 560.0, |ui| {
                    ui.add_space(ui.available_height() * 0.18);
                    theme::card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        theme::title(ui, "Ainda não há controles para editar", None);
                        ui.label(theme::muted(self.load_error.clone().unwrap_or_else(|| "Primeiro selecione a pasta do jogo. Seus controles aparecerão aqui depois que o truekeys for instalado.".into())));
                        ui.add_space(10.0);
                        if ui.add(theme::primary("Ir para Instalar")).clicked() {
                            shared.show_install = true;
                        }
                    });
                });
            });
            return;
        }
        self.sidebar(ctx);
        self.drawer(ctx, shared);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(24, 18))).show(ctx, |ui| {
            self.header(ui, shared);
            ui.add_space(10.0);
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                self.board(ui, shared);
                ui.add_space(10.0);
                self.legend(ui);
            });
        });
        self.capture_overlay(ctx, shared);
        self.picker_dialog(ctx, shared);
        self.preset_dialogs(ctx, shared);
        self.import_dialog(ctx, shared);
        // A preset file dropped on the window: import it.
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if let Some(path) = dropped.first() {
            self.open_import(path, shared);
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        if self.capture.is_some() || ctx.wants_keyboard_input() {
            return;
        }
        let (undo, redo, save) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::COMMAND, egui::Tecla::Z),
                i.consume_key(egui::Modifiers::COMMAND, egui::Tecla::Y) || i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Tecla::Z),
                i.consume_key(egui::Modifiers::COMMAND, egui::Tecla::S),
            )
        });
        if let Some(ed) = self.ed.as_mut() {
            if undo {
                ed.undo();
            }
            if redo {
                ed.redo();
            }
            if save && ed.dirty() && !shared.busy() {
                self.save(shared);
            }
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let issues: BTreeMap<&str, usize> = self.ed.as_ref().map_or_else(BTreeMap::new, |ed| {
            let mut m = BTreeMap::new();
            for w in &ed.warnings {
                if let Some(s) = w.state {
                    *m.entry(s).or_insert(0) += 1;
                }
            }
            m
        });
        egui::SidePanel::left("states")
            .resizable(false)
            .exact_width(184.0)
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin { left: 12, right: 12, top: 16, bottom: 12 }).stroke(Stroke::new(1.0_f32, theme::LINE)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for group in model::GROUPS {
                        ui.label(RichText::new(group.to_uppercase()).size(11.0).color(theme::FAINT).extra_letter_spacing(0.8));
                        ui.add_space(2.0);
                        for s in STATES.iter().filter(|s| s.group == group) {
                            let selected = std::ptr::eq(self.state, s);
                            if side_item(ui, s.label, selected, issues.get(s.id).copied().unwrap_or(0)).clicked() {
                                self.state = s;
                            }
                        }
                        ui.add_space(14.0);
                    }
                });
            });
    }

    fn header(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let Some(ed) = self.ed.as_ref() else { return };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(self.state.label).size(22.0).strong().color(theme::TEXT));
                if let Some(n) = self.state.note {
                    ui.label(RichText::new(n).color(theme::MUTED).size(13.0));
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let n = ed.warnings.len();
                let (text, color) = if n == 0 { ("Nenhum problema".to_string(), theme::GOOD) } else { (format!("{n} issue{}", if n == 1 { "" } else { "s" }), theme::WARN) };
                if theme::pill(ui, &text, color).interact(Sense::click()).on_hover_text("Mostrar os problemas").clicked() {
                    self.drawer = Drawer::Problemas;
                    self.drawer_open = true;
                }
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Pesquisar ações ou teclas").desired_width(240.0).margin(egui::vec2(10.0, 6.0)));
            });
        });
        // Banners: what waits for the game to close; a change made outside the app.
        if let Some(text) = shared.pending() {
            let (added, removed) = crate::editor::swap::native_diff(&ed.base, &text);
            let n = added.len() + removed.len();
            ui.add_space(8.0);
            banner(ui, theme::ACCENT, &format!("{n} tecla nativa change{} from \"{}\" will be written when the game closes (changing them mid-game can crash it).", if n == 1 { "" } else { "s" }, shared.settings.pending_label), None);
        }
        if self.outside_change {
            ui.add_space(8.0);
            let mut reload = false;
            banner(ui, theme::WARN, "truekeys.ini was changed outside the app while you had unsaved changes here.", Some(&mut |ui: &mut egui::Ui| {
                if ui.button("Manter os meus").clicked() {
                    self.outside_change = false;
                }
                if ui.button("Carregar o arquivo").clicked() {
                    reload = true;
                }
            }));
            if reload {
                if let Some(ed) = self.ed.as_mut() {
                    let base = ed.base.clone();
                    ed.set_text(base);
                }
                self.outside_change = false;
            }
        }
    }

    fn legend(&self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            for c in Category::ALL {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let (r, p) = ui.allocate_painter(egui::vec2(10.0, 10.0), Sense::hover());
                    p.rect_filled(r.rect, CornerRadius::same(3), cat_color(c));
                    ui.label(RichText::new(c.name()).color(theme::MUTED).size(12.0));
                });
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (r, p) = ui.allocate_painter(egui::vec2(10.0, 10.0), Sense::hover());
                p.circle_filled(r.rect.center(), 3.5, theme::ACCENT);
                ui.label(RichText::new("Alterado em relação ao padrão").color(theme::MUTED).size(12.0));
            });
            ui.label(RichText::new("Texto esmaecido: herdado de uma seção principal").color(theme::FAINT).size(12.0));
        });
    }

    /// The keyboard, the navigation block, the numpad (when shown) and the mouse.
    fn board(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let state = self.state;
        let search = self.search.trim().to_ascii_lowercase();
        let Some(ed) = self.ed.as_mut() else { return };
        let (view, def) = ed.views(state);
        let view = view.clone();
        let def = def.clone();
        let numpad_used = view.keys.iter().any(|(k, s)| k.starts_with("Num") && !s.controls.is_empty());
        let numpad = self.show_numpad || numpad_used;

        let avail = ui.available_width().max(700.0);
        // Units: main 15, gap, nav 3, gap, numpad 4, gap, mouse column (3 units).
        let units = 15.0 + 0.3 + 3.0 + if numpad { 0.3 + 4.0 } else { 0.0 } + 0.35 + 2.6;
        let u = (avail / units).clamp(40.0, 76.0);
        // Caps are a little taller than wide: two lines of label under the key's name.
        let h = (u * 1.12).max(50.0);
        let gap = (u * 0.07).max(3.0);
        let origin = ui.cursor().min;
        let mut max = origin;
        let mut cap = |ui: &mut egui::Ui, this: &mut BindingsTab, key: &str, text: &str, rect: Rect| {
            this.keycap(ui, shared, &view, &def, key, text, rect.shrink(gap / 2.0), &search);
        };
        let mut place = |ui: &mut egui::Ui, this: &mut BindingsTab, rows: &[layout::Row], x0: f32| -> Pos2 {
            let mut y = origin.y;
            let mut far = Pos2::new(x0, origin.y);
            for row in rows {
                match row {
                    layout::Row::Gap => y += u * 0.3,
                    layout::Row::Teclas(keys) => {
                        let mut x = x0;
                        for k in keys.iter() {
                            let w = k.width * u;
                            if !k.key.is_empty() {
                                cap(ui, this, k.key, k.cap, Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)));
                            }
                            x += w;
                        }
                        far.x = far.x.max(x);
                        y += h;
                    }
                }
            }
            far.y = y;
            far
        };
        let a = place(ui, self, layout::MAIN, origin.x);
        let b = place(ui, self, layout::NAV, a.x + u * 0.3);
        let mut right = b.x;
        max.y = max.y.max(a.y).max(b.y);
        if numpad {
            let c = place(ui, self, layout::NUMPAD, b.x + u * 0.3);
            right = c.x;
            max.y = max.y.max(c.y);
        }
        // Mouse: a body outline with its buttons in a column beside it.
        let mx = right + u * 0.35;
        let col_w = u * 2.6;
        let body = Rect::from_min_size(Pos2::new(mx + col_w * 0.36, origin.y), Vec2::new(col_w * 0.28, h * 0.95));
        let p = ui.painter();
        p.rect(body, CornerRadius { nw: 60, ne: 60, sw: 40, se: 40 }, theme::CAP_OFF, Stroke::new(1.0_f32, theme::CAP_EDGE), egui::StrokeKind::Inside);
        p.line_segment([Pos2::new(body.center().x, body.top()), Pos2::new(body.center().x, body.top() + body.height() * 0.42)], Stroke::new(1.0_f32, theme::CAP_EDGE));
        let mut y = body.bottom() + u * 0.2;
        for (key, text) in layout::MOUSE {
            cap(ui, self, key, text, Rect::from_min_size(Pos2::new(mx, y), Vec2::new(col_w, h * 0.72)));
            y += h * 0.72;
        }
        max.y = max.y.max(y);
        max.x = mx + col_w;
        ui.allocate_rect(Rect::from_min_max(origin, max), Sense::hover());
        self.drag_ghost(ui);
        if !numpad_used {
            ui.add_space(6.0);
            ui.checkbox(&mut self.show_numpad, RichText::new("Mostrar teclado numérico").color(theme::MUTED).size(12.0));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn keycap(&mut self, ui: &mut egui::Ui, shared: &mut Shared, view: &View, def: &View, key: &str, cap: &str, rect: Rect, search: &str) {
        let slot = view.keys.get(key);
        let primary = slot.and_then(model::primary);
        let extra = slot.map_or(0, model::extra_count);
        let changed = model::slot_sig(slot) != model::slot_sig(def.keys.get(key));
        let selected = self.selected.as_deref() == Some(key);
        let id = ui.id().with(("cap", key));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        let matches = search.is_empty()
            || key.to_ascii_lowercase().contains(search)
            || key_label(key).to_ascii_lowercase().contains(search)
            || slot.is_some_and(|s| s.controls.iter().any(|c| c.label.to_ascii_lowercase().contains(search) || c.words.iter().any(|w| w.to_ascii_lowercase().contains(search))));
        let dim = if matches { 1.0 } else { 0.25 };
        // While a key is dragged, egui reports no hover on the others: use the pointer itself.
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let under_pointer = pointer.is_some_and(|p| rect.contains(p));
        let drop_target = self.drag.as_deref().is_some_and(|d| d != key) && under_pointer;
        let dragged_here = self.drag.as_deref() == Some(key);
        let dim = if dragged_here { dim * 0.35 } else { dim };

        let p = ui.painter();
        let bound = primary.is_some();
        let fill = match (bound, resp.hovered() || drop_target) {
            (true, true) => Color32::from_rgb(0x2f, 0x36, 0x46),
            (true, false) => theme::CAP,
            (false, true) => Color32::from_rgb(0x24, 0x29, 0x35),
            (false, false) => theme::CAP_OFF,
        };
        let edge = if selected && !drop_target { theme::ACCENT } else if bound { theme::CAP_EDGE } else { theme::LINE };
        let r = CornerRadius::same(7);
        p.rect(rect, r, fill.gamma_multiply(dim), Stroke::new(if selected && !drop_target { 2.0_f32 } else { 1.0_f32 }, edge.gamma_multiply(dim)), egui::StrokeKind::Inside);
        if drop_target {
            // Where it lands: a dashed accent outline, as the web editor had.
            let q = rect.shrink(1.5);
            let pts = [q.left_top(), q.right_top(), q.right_bottom(), q.left_bottom(), q.left_top()];
            p.extend(egui::Shape::dashed_line(&pts, Stroke::new(2.5_f32, theme::ACCENT), 6.0, 4.0));
        }
        let pad = 5.0;
        if let Some(c) = primary {
            // Category bar on the left.
            let bar = Rect::from_min_size(rect.min + Vec2::new(3.0, 5.0), Vec2::new(3.0, rect.height() - 10.0));
            p.rect_filled(bar, CornerRadius::same(2), cat_color(c.cat).gamma_multiply(dim));
        }
        let text_x = rect.left() + if bound { 10.0 } else { 7.0 };
        let name_color = if bound { theme::MUTED } else { theme::CAP_OFF_TEXT };
        let label = primary.map(|c| {
            let color = if c.inherited || (c.alias && !c.internal_alias) { theme::MUTED } else { theme::TEXT };
            let short = cap_label(&c.label);
            (if extra > 0 { format!("{short} +{extra}") } else { short }, color)
        });
        let wrap_w = rect.right() - 4.0 - text_x;
        if rect.height() < 40.0 {
            // A short row (the mouse's buttons): name, then the label on the same line.
            let name = ui.painter().layout_no_wrap(cap.to_string(), egui::FontId::proportional(11.0), name_color.gamma_multiply(dim));
            let name_w = name.size().x;
            p.galley(Pos2::new(text_x, rect.center().y - name.size().y / 2.0), name, name_color);
            if let Some((text, color)) = label {
                let g = one_line(ui, text, 12.0, color.gamma_multiply(dim), wrap_w - name_w - 8.0, 1);
                p.galley(Pos2::new(text_x + name_w + 8.0, rect.center().y - g.size().y / 2.0), g, color);
            }
        } else {
            let name_y = rect.top() + pad - 1.0;
            match cap {
                // The arrow keys: drawn, since not every font has the arrows.
                "↑" | "↓" | "←" | "→" => {
                    let c = Pos2::new(text_x + 5.0, name_y + 6.0);
                    let (dx, dy) = match cap { "↑" => (0.0, -1.0), "↓" => (0.0, 1.0), "←" => (-1.0, 0.0), _ => (1.0, 0.0) };
                    let tip = c + Vec2::new(dx, dy) * 4.5;
                    let side = Vec2::new(-dy, dx) * 4.0;
                    let back = c - Vec2::new(dx, dy) * 3.5;
                    p.add(egui::Shape::convex_polygon(vec![tip, back + side, back - side], name_color.gamma_multiply(dim), Stroke::NONE));
                }
                _ => {
                    p.text(Pos2::new(text_x, name_y), egui::Align2::LEFT_TOP, cap, egui::FontId::proportional(10.5), name_color.gamma_multiply(dim));
                }
            }
            if let Some((text, color)) = label {
                // As many rows as the keycap has room for (up to three).
                let room = rect.bottom() - (rect.top() + pad + 14.0) - 3.0;
                let rows = ((room / 13.5).floor() as usize).clamp(1, 3);
                let g = fitted(ui, text, 11.0, color.gamma_multiply(dim), wrap_w, rows);
                p.galley(Pos2::new(text_x, rect.top() + pad + 14.0), g, color);
            }
        }
        if changed {
            p.circle_filled(Pos2::new(rect.right() - pad - 1.0, rect.top() + pad + 3.0), 3.0, theme::ACCENT.gamma_multiply(dim));
        }
        // Hover: everything the key does.
        let resp = if let Some(s) = slot.filter(|s| !s.controls.is_empty()) {
            resp.on_hover_ui(|ui| {
                ui.label(RichText::new(format!("{} · {}", key_label(key), self.state.label)).strong());
                for c in s.controls.iter() {
                    ui.horizontal(|ui| {
                        let (r, p) = ui.allocate_painter(egui::vec2(8.0, 14.0), Sense::hover());
                        p.circle_filled(r.rect.center(), 3.5, cat_color(c.cat));
                        ui.label(&c.label);
                        if c.inherited {
                            ui.label(RichText::new(format!("de [{}]", c.section.as_deref().unwrap_or(""))).color(theme::FAINT).size(12.0));
                        }
                    });
                }
            })
        } else {
            resp
        };
        if resp.clicked() {
            self.selected = Some(key.to_string());
            self.drawer = Drawer::Tecla;
            self.drawer_open = true;
        }
        if resp.drag_started() && bound {
            self.drag = Some(key.to_string());
            self.ghost = Some(Ghost {
                cap: cap.to_string(),
                label: primary.map(|c| cap_label(&c.label)).unwrap_or_default(),
                color: primary.map_or(theme::CAP_EDGE, |c| cat_color(c.cat)),
                // A long key (the space bar) is shown at a key-ish size under the pointer.
                size: Vec2::new(rect.width().min(rect.height() * 2.4), rect.height()),
                grab: pointer.map_or(Vec2::ZERO, |p| (p - rect.min).min(Vec2::new(rect.height() * 2.4 - 12.0, rect.height()))),
            });
        }
        // Drop: swap the dragged key with this one.
        if let Some(from) = self.drag.clone() {
            if ui.input(|i| i.pointer.any_released()) && under_pointer && from != key {
                let state = self.state.id;
                let to = key.to_string();
                if let Some(ed) = self.ed.as_mut() {
                    // A swap's notes (which section a key falls back to) are noise here.
                    ed.edit(shared, |d| ops::swap_keys(d, state, &from, &to).map(|(d, _)| (d, Vec::new())));
                }
                self.selected = Some(to);
                self.drag = None;
                self.ghost = None;
            }
        }
    }

    /// The dragged key's picture under the pointer, above everything; let go anywhere else and
    /// nothing changes.
    fn drag_ghost(&mut self, ui: &mut egui::Ui) {
        if self.drag.is_none() {
            return;
        }
        if ui.input(|i| i.pointer.any_released() || !i.pointer.any_down()) {
            self.drag = None;
            self.ghost = None;
            return;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        ui.ctx().request_repaint();
        let (Some(g), Some(pos)) = (self.ghost.clone(), ui.input(|i| i.pointer.latest_pos())) else { return };
        let rect = Rect::from_min_size(pos - g.grab, g.size);
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("drag-ghost")));
        p.add(egui::epaint::RectShape::filled(rect.translate(Vec2::new(0.0, 6.0)), CornerRadius::same(8), Color32::from_black_alpha(70)).with_blur_width(14.0));
        p.rect(rect, CornerRadius::same(7), theme::CAP.gamma_multiply(0.92), Stroke::new(1.5_f32, theme::ACCENT), egui::StrokeKind::Inside);
        p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(3.0, 5.0), Vec2::new(3.0, rect.height() - 10.0)), CornerRadius::same(2), g.color);
        p.text(rect.min + Vec2::new(10.0, 4.0), egui::Align2::LEFT_TOP, &g.cap, egui::FontId::proportional(10.5), theme::MUTED);
        let galley = fitted(ui, g.label.clone(), 11.0, theme::TEXT, rect.width() - 14.0, 2);
        p.galley(rect.min + Vec2::new(10.0, 19.0), galley, theme::TEXT);
    }

    fn drawer(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        let n_issues = self.ed.as_ref().map_or(0, |e| e.warnings.len());
        let n_changes = self.ed.as_ref().map_or(0, |e| doc::diff_hunks(&e.base, &e.text, 0).iter().map(|h| h.iter().filter(|l| l.kind != ' ').count()).sum());
        egui::TopBottomPanel::bottom("drawer")
            .resizable(self.drawer_open)
            .min_height(if self.drawer_open { 180.0 } else { 0.0 })
            .default_height(230.0)
            .max_height(520.0)
            .frame(egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0_f32, theme::LINE)).inner_margin(egui::Margin { left: 20, right: 20, top: 8, bottom: 12 }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (d, name) in [(Drawer::Tecla, "Tecla".to_string()), (Drawer::Problemas, count_label("Problemas", n_issues)), (Drawer::Changes, count_label("Alterações não salvas", n_changes))] {
                        if super::tab_button(ui, &name, self.drawer == d && self.drawer_open).clicked() {
                            if self.drawer == d {
                                self.drawer_open = !self.drawer_open;
                            } else {
                                self.drawer = d;
                                self.drawer_open = true;
                            }
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(theme::ghost(RichText::new(if self.drawer_open { "Ocultar" } else { "Mostrar" }).color(theme::MUTED))).clicked() {
                            self.drawer_open = !self.drawer_open;
                        }
                    });
                });
                if !self.drawer_open {
                    return;
                }
                ui.add_space(6.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.drawer {
                    Drawer::Tecla => self.key_panel(ui, shared),
                    Drawer::Problemas => self.issues_panel(ui),
                    Drawer::Changes => self.changes_panel(ui),
                });
            });
    }

    fn key_panel(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let Some(key) = self.selected.clone() else {
            ui.add_space(8.0);
            ui.label(theme::muted("Clique em uma tecla no teclado para ver e alterar sua função. Arraste uma tecla sobre outra para trocá-las."));
            return;
        };
        let state = self.state;
        let Some(ed) = self.ed.as_mut() else { return };
        let (view, def) = ed.views(state).clone();
        let slot = view.keys.get(&key).cloned().unwrap_or_default();
        let def_sig = model::slot_sig(def.keys.get(&key));
        let changed = model::slot_sig(Some(&slot)) != def_sig;
        ui.horizontal(|ui| {
            let name = key_label(&key);
            ui.label(RichText::new(if name.chars().count() == 1 && !name.chars().all(char::is_alphanumeric) { format!("{key} ({name})") } else { name }).size(18.0).strong().color(theme::TEXT));
            ui.label(RichText::new(format!("in {}", state.label)).color(theme::MUTED));
            if changed {
                theme::pill(ui, "Alterado", theme::ACCENT);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(changed, egui::Button::new("Restaurar padrão")).clicked() {
                    let default = Doc::parse(crate::editor::default_ini());
                    ed.edit(shared, |d| ops::reset_key(d, &default, state.id, &key));
                }
                let has = slot.controls.iter().any(|c| !c.blocked);
                if ui.add_enabled(has, egui::Button::new("Desvincular tecla")).clicked() {
                    ed.edit(shared, |d| ops::clear_key(d, state.id, &key));
                }
                if ui.add_enabled(has, egui::Button::new("Mover para outra tecla…")).clicked() {
                    self.capture = Some(Capture::WholeTecla { from: key.clone() });
                    self.capture_mods = egui::Modifiers::NONE;
                }
                if ui.add(theme::primary("Adicionar ação…")).on_hover_text("Adicionar outra ação a esta tecla neste estado").clicked() {
                    self.picker = Some(Picker { key: key.clone(), query: String::new(), to: AddTo::Section, unnamed: false, focus: true });
                }
            });
        });
        ui.add_space(6.0);
        let rows = model::key_rows(&ed.model, &slot);
        if rows.is_empty() {
            ui.label(theme::muted("Esta tecla não faz nada aqui. Adicione uma ação para atribuir uma função a ela."));
            return;
        }
        // One list: a row per game action, its route and timing as small tags, its own buttons.
        egui::Frame::new().fill(theme::RAISED).corner_radius(10).inner_margin(egui::Margin::symmetric(4, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut hovered: Option<String> = None;
            for (i, row) in rows.iter().enumerate() {
                if i > 0 {
                    let y = ui.cursor().top();
                    let x = ui.max_rect().x_range();
                    ui.painter().hline((x.min + 12.0)..=(x.max - 12.0), y, Stroke::new(1.0_f32, theme::LINE));
                }
                let id = format!("{}|{}|{i}", state.id, key);
                let open = self.expanded.contains(&id);
                let members: Option<&Vec<String>> = match &row.kind {
                    model::RowKind::Group { members, .. } | model::RowKind::Also(members) => Some(members),
                    _ => None,
                };
                let show_buttons = self.hover_row.as_deref() == Some(id.as_str()) || self.capture.is_some();
                let line = ui.horizontal(|ui| {
                    ui.set_min_height(36.0);
                    ui.add_space(8.0);
                    let (r, p) = ui.allocate_painter(egui::vec2(3.0, 18.0), Sense::hover());
                    p.rect_filled(r.rect, CornerRadius::same(2), cat_color(row.cat).gamma_multiply(if matches!(row.kind, model::RowKind::Also(_) | model::RowKind::Blocked) { 0.4 } else { 1.0 }));
                    ui.add_space(6.0);
                    row_title(ui, row);
                    if let Some(m) = members {
                        let t = if open { "Ocultar".to_string() } else { format!("{} action{}", m.len(), if m.len() == 1 { "" } else { "s" }) };
                        if ui.add(theme::ghost(RichText::new(t).size(12.0).color(theme::ACCENT))).clicked() {
                            if open {
                                self.expanded.remove(&id);
                            } else {
                                self.expanded.insert(id.clone());
                            }
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(6.0);
                        let editable = !matches!(row.kind, model::RowKind::Also(_) | model::RowKind::Blocked);
                        if !editable || !show_buttons {
                            ui.add_space(150.0); // where the buttons appear: the tags stay put
                        }
                        if editable && show_buttons {
                            if ui.add(egui::Button::new(RichText::new("Remover").size(12.5))).on_hover_text(remove_hint(row)).clicked() {
                                let (r2, k) = (row.clone(), key.clone());
                                ed.edit(shared, |d| ops::remove_row(d, state.id, &k, &r2));
                            }
                            if ui.add(egui::Button::new(RichText::new("Mover…").size(12.5))).on_hover_text("Depois pressione a tecla ou o botão do mouse para onde deseja movê-la").clicked() {
                                self.capture = Some(Capture::Row { row: row.clone(), from: key.clone() });
                                self.capture_mods = egui::Modifiers::NONE;
                            }
                        }
                        for t in row_tags(row).into_iter().rev() {
                            ui.label(RichText::new(t).size(11.5).color(theme::FAINT));
                        }
                    });
                });
                if ui.rect_contains_pointer(line.response.rect) {
                    hovered = Some(id.clone());
                    ui.painter().rect_filled(line.response.rect.shrink2(egui::vec2(2.0, 1.0)), CornerRadius::same(6), Color32::from_white_alpha(3));
                }
                if let (true, Some(m)) = (open, members) {
                    ui.add_space(2.0);
                    // The controller button's other actions are ordinary actions: each moves or goes
                    // on its own. A group's actions only go together (it is one word).
                    let single = matches!(row.kind, model::RowKind::Also(_));
                    for (j, a) in m.iter().enumerate() {
                        let mid = format!("{id}|{j}");
                        let show = single && (self.hover_row.as_deref() == Some(mid.as_str()) || self.capture.is_some());
                        let sub = ui.horizontal(|ui| {
                            ui.set_min_height(26.0);
                            ui.set_min_width(ui.available_width());
                            ui.add_space(32.0);
                            action_name(ui, a, 13.0);
                            if show {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.add_space(6.0);
                                    let one = model::Row { kind: model::RowKind::Action(a.clone()), src: row.src.clone(), when: row.when.clone(), cat: row.cat };
                                    if ui.add(egui::Button::new(RichText::new("Remover").size(12.0))).on_hover_text(remove_hint(&one)).clicked() {
                                        let k = key.clone();
                                        ed.edit(shared, |d| ops::remove_row(d, state.id, &k, &one));
                                    }
                                    if ui.add(egui::Button::new(RichText::new("Mover…").size(12.0))).on_hover_text("Depois pressione a tecla ou o botão do mouse para onde deseja movê-la").clicked() {
                                        self.capture = Some(Capture::Row { row: one.clone(), from: key.clone() });
                                        self.capture_mods = egui::Modifiers::NONE;
                                    }
                                });
                            }
                        });
                        if single && ui.rect_contains_pointer(sub.response.rect) {
                            hovered = Some(mid);
                            ui.painter().rect_filled(sub.response.rect.shrink2(egui::vec2(2.0, 0.0)), CornerRadius::same(6), Color32::from_white_alpha(3));
                        }
                    }
                    ui.add_space(6.0);
                }
            }
            if hovered != self.hover_row {
                self.hover_row = hovered;
                ui.ctx().request_repaint();
            }
        });
    }

    fn issues_panel(&mut self, ui: &mut egui::Ui) {
        let Some(ed) = self.ed.as_ref() else { return };
        if ed.warnings.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new("Nenhum problema: every key and action is one truekeys understands, nothing clashes, and everything the game needs has a key.").color(theme::GOOD));
            return;
        }
        let warnings = ed.warnings.clone();
        for w in warnings {
            ui.horizontal(|ui| {
                let color = match w.kind {
                    WarnKind::Syntax => theme::BAD,
                    WarnKind::Conflict | WarnKind::Missing => theme::WARN,
                };
                let (r, p) = ui.allocate_painter(egui::vec2(8.0, 16.0), Sense::hover());
                p.circle_filled(r.rect.center(), 3.5, color);
                ui.label(RichText::new(&w.text).color(theme::TEXT));
                if let Some(sid) = w.state {
                    if ui.add(theme::ghost(RichText::new("Mostrar").color(theme::ACCENT))).clicked() {
                        if let Some(s) = model::state(sid) {
                            self.state = s;
                        }
                        if let Some(k) = &w.key {
                            self.selected = Some(k.clone());
                            self.drawer = Drawer::Tecla;
                        }
                    }
                }
            });
        }
    }

    fn changes_panel(&mut self, ui: &mut egui::Ui) {
        let Some(ed) = self.ed.as_ref() else { return };
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.changes_vs_default, false, "Alterações não salvas");
            ui.selectable_value(&mut self.changes_vs_default, true, "Tudo o que foi alterado em relação ao padrão");
        });
        ui.add_space(6.0);
        let (a, b) = if self.changes_vs_default { (crate::editor::default_ini(), ed.text.as_str()) } else { (ed.base.as_str(), ed.text.as_str()) };
        let hunks = doc::diff_hunks(a, b, 1);
        if hunks.is_empty() {
            ui.label(theme::muted(if self.changes_vs_default { "Seu arquivo está igual ao padrão." } else { "Não há alterações não salvas." }));
            return;
        }
        egui::Frame::new().fill(theme::CAP_OFF).corner_radius(8).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (i, h) in hunks.iter().enumerate() {
                if i > 0 {
                    ui.label(RichText::new("…").color(theme::FAINT));
                }
                for l in h {
                    let (prefix, color) = match l.kind {
                        '+' => ("+ ", theme::GOOD),
                        '-' => ("− ", theme::BAD),
                        _ => ("  ", theme::FAINT),
                    };
                    ui.label(RichText::new(format!("{prefix}{}", l.text)).monospace().size(12.0).color(color));
                }
            }
        });
    }

    /// While waiting for a key: a dimmed screen with a prompt; any key, mouse button or wheel notch
    /// answers (Esc cancela).
    fn capture_overlay(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        let Some(cap) = self.capture.clone() else { return };
        let what = match &cap {
            Capture::Row { row, from } => format!("the new key for {} (now {})", row_label(row), key_label(from)),
            Capture::WholeTecla { from } => format!("the key that should do what {} does", key_label(from)),
        };
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("capture")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(170));
            let card = Rect::from_center_size(rect.center(), Vec2::new(460.0, 150.0));
            ui.painter().rect(card, CornerRadius::same(14), theme::RAISED, Stroke::new(1.0_f32, theme::ACCENT), egui::StrokeKind::Inside);
            ui.painter().text(card.center() - Vec2::new(0.0, 28.0), egui::Align2::CENTER_CENTER, "Pressione uma tecla ou botão do mouse", egui::FontId::proportional(20.0), theme::TEXT);
            ui.painter().text(card.center() + Vec2::new(0.0, 6.0), egui::Align2::CENTER_CENTER, &what, egui::FontId::proportional(13.5), theme::MUTED);
            ui.painter().text(card.center() + Vec2::new(0.0, 40.0), egui::Align2::CENTER_CENTER, "Esc cancela", egui::FontId::proportional(12.0), theme::FAINT);
            let _ = resp;
        });
        // What was pressed?
        let (pressed, mods_now) = ctx.input(|i| {
            let mut got: Option<&'static str> = None;
            let mut cancel = false;
            for e in &i.events {
                match e {
                    egui::Event::Tecla { key: egui::Tecla::Escape, pressed: true, .. } => cancel = true,
                    egui::Event::Tecla { key, pressed: true, .. } => got = got.or(keys::key_from_egui(*key)),
                    egui::Event::PointerButton { button, pressed: true, .. } => got = got.or(keys::key_from_pointer(*button)),
                    egui::Event::MouseRoda { delta, .. } if delta.y != 0.0 => got = got.or(Some(if delta.y > 0.0 { "WheelUp" } else { "WheelDown" })),
                    _ => {}
                }
            }
            (if cancel { Some(None) } else { got.map(Some) }, i.modifiers)
        });
        // A modifier alone: pressed and let go with nothing else.
        let mut chosen = None;
        match pressed {
            Some(None) => {
                self.capture = None;
                return;
            }
            Some(Some(k)) => chosen = Some(k.to_string()),
            None => {
                if mods_now.any() {
                    self.capture_mods |= mods_now;
                } else if self.capture_mods.any() {
                    chosen = keys::modifier_keys(self.capture_mods).first().map(|s| s.to_string());
                }
            }
        }
        let Some(to) = chosen else {
            ctx.request_repaint();
            return;
        };
        self.capture = None;
        let state = self.state.id;
        let Some(ed) = self.ed.as_mut() else { return };
        match cap {
            Capture::Row { row, from } => ed.edit(shared, |d| ops::move_row(d, state, &from, &row, &to)),
            Capture::WholeTecla { from } => ed.edit(shared, |d| ops::swap_keys(d, state, &from, &to).map(|(d, _)| (d, Vec::new()))),
        }
        self.selected = Some(to);
    }

    /// "Add an action": search the game's actions, pick one, and it goes on the key.
    fn picker_dialog(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        let Some(pk) = self.picker.as_mut() else { return };
        let state = self.state;
        let mut chosen: Option<String> = None;
        let mut chosen_opt: Option<&'static str> = None;
        let mut close = false;
        // Where truekeys' own keys are now (None: off).
        let self_opts: BTreeMap<&str, Option<String>> = match self.ed.as_ref() {
            Some(ed) => model::KEY_OPTIONS.iter().map(|(n, _, _)| (*n, ed.model.option(n).and_then(crate::editor::keys::canon_key))).collect(),
            None => BTreeMap::new(),
        };
        let modal = egui::Modal::new(egui::Id::new("action-picker")).frame(egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0_f32, theme::LINE)).corner_radius(14).inner_margin(20)).show(ctx, |ui| {
            ui.set_width(640.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Adicionar uma ação a {}", key_label(&pk.key))).size(18.0).strong());
                ui.label(theme::muted(format!("in {}", state.label)));
            });
            ui.add_space(8.0);
            let edit = ui.add(egui::TextEdit::singleline(&mut pk.query).hint_text("Pesquisar: pular, recarregar, buzina, zoom do mapa…").desired_width(f32::INFINITY).margin(egui::vec2(10.0, 8.0)));
            if pk.focus {
                edit.request_focus();
                pk.focus = false;
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(theme::muted("Adicionar como"));
                ui.selectable_value(&mut pk.to, AddTo::Section, "Neste estado, imediatamente").on_hover_text(format!("Será incluído em [{}]: funciona imediatamente, mesmo com o jogo em execução.", state.sections[0]));
                ui.selectable_value(&mut pk.to, AddTo::Native, "Tecla nativa").on_hover_text("Controle nativo do jogo: os avisos mostrarão esta tecla. Entra em vigor quando o jogo iniciar; cada ação tem uma única tecla nativa.");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut pk.unnamed, RichText::new("Mostrar unnamed and unusable actions").color(theme::MUTED).size(12.0));
                });
            });
            ui.add_space(6.0);
            let mut contexts: Vec<&str> = state.classes.to_vec();
            contexts.extend(["any", state.id]);
            let hits: Vec<_> = actions::search(&pk.query, &contexts).into_iter().filter(|a| pk.unnamed || (a.named && a.control != actions::GameControl::None)).take(150).collect();
            // truekeys' own keys ([options]) that count in this state and match the search.
            let words: Vec<String> = pk.query.split_whitespace().map(str::to_ascii_lowercase).collect();
            let opts: Vec<&(&str, &str, &str)> = model::KEY_OPTIONS
                .iter()
                .filter(|(n, l, a)| model::key_option_in(n, state) && words.iter().all(|w| format!("{n} {l} {a} truekeys").to_ascii_lowercase().contains(w.as_str())))
                .collect();
            egui::ScrollArea::vertical().max_height(400.0).auto_shrink([false, false]).show(ui, |ui| {
                if hits.is_empty() && opts.is_empty() {
                    ui.label(theme::muted("Nenhuma ação encontrada."));
                }
                for (name, label, about) in opts {
                    let now = self_opts.get(*name).cloned().flatten();
                    let resp = egui::Frame::new().fill(theme::RAISED).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (r, p) = ui.allocate_painter(egui::vec2(4.0, 18.0), Sense::hover());
                            p.rect_filled(r.rect, CornerRadius::same(2), theme::ACCENT);
                            ui.label(RichText::new(*label).color(theme::TEXT).size(14.5));
                            ui.label(RichText::new("Tecla do truekeys").color(theme::FAINT).size(12.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(*name).monospace().size(11.5).color(theme::FAINT));
                            });
                        });
                        let where_now = match &now {
                            Some(k) if crate::editor::keys::key_eq(k, &pk.key) => "Já está atribuída a esta tecla.".to_string(),
                            Some(k) => format!("Será movida de {} para cá: cada ação só pode ficar em uma tecla.", key_label(k)),
                            None => "Desativada no momento: isto atribuirá uma tecla a ela.".to_string(),
                        };
                        ui.label(RichText::new(format!("{about} {where_now}")).color(theme::MUTED).size(12.5));
                    });
                    let r = ui.interact(resp.response.rect, ui.id().with(("pick-opt", *name)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.hovered() {
                        ui.painter().rect_stroke(resp.response.rect, CornerRadius::same(8), Stroke::new(1.0_f32, theme::ACCENT), egui::StrokeKind::Inside);
                    }
                    if r.clicked() {
                        chosen_opt = Some(*name);
                    }
                    ui.add_space(4.0);
                }
                for a in hits {
                    let resp = egui::Frame::new().fill(theme::RAISED).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (r, p) = ui.allocate_painter(egui::vec2(4.0, 18.0), Sense::hover());
                            p.rect_filled(r.rect, CornerRadius::same(2), cat_color(a.cat));
                            ui.label(RichText::new(&a.label).color(theme::TEXT).size(14.5));
                            if !a.context.is_empty() && a.context != "any" {
                                ui.label(RichText::new(&a.context).color(theme::FAINT).size(12.0));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(&a.name).monospace().size(11.5).color(theme::FAINT));
                            });
                        });
                        if a.control == actions::GameControl::None {
                            ui.label(RichText::new("Não há controle correspondente no jogo: atribuir uma tecla a isso não terá efeito.").color(theme::WARN).size(12.0));
                        }
                        if !a.purpose.is_empty() {
                            ui.label(RichText::new(&a.purpose).color(theme::MUTED).size(12.5));
                        }
                    });
                    let r = ui.interact(resp.response.rect, ui.id().with(("pick", a.index)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.hovered() {
                        ui.painter().rect_stroke(resp.response.rect, CornerRadius::same(8), Stroke::new(1.0_f32, theme::ACCENT), egui::StrokeKind::Inside);
                    }
                    if r.clicked() {
                        chosen = Some(a.name.clone());
                    }
                    ui.add_space(4.0);
                }
            });
            ui.add_space(8.0);
            if ui.button("Cancelar").clicked() {
                close = true;
            }
        });
        if modal.should_close() {
            close = true;
        }
        if let Some(name) = chosen_opt {
            let key = pk.key.clone();
            if let Some(ed) = self.ed.as_mut() {
                ed.edit(shared, |d| ops::set_option(d, "options", name, &key));
            }
            self.selected = Some(key);
            close = true;
        }
        if let Some(name) = chosen {
            let (key, to) = (pk.key.clone(), pk.to);
            if let Some(ed) = self.ed.as_mut() {
                ed.edit(shared, |d| ops::add_action(d, state.id, &key, &name, to));
            }
            self.selected = Some(key);
            close = true;
        }
        if close {
            self.picker = None;
        }
    }

    /// The Settings tab's cards that edit truekeys.ini itself: mouse and timing, logging, presets
    /// and opening / exporting a file. Salvard with the Bindings tab's Salvar.
    pub fn settings_cards(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let Some(ed) = self.ed.as_mut() else { return };
        ui.columns(2, |cols| {
            theme::card().show(&mut cols[0], |ui| {
                ui.set_width(ui.available_width());
                theme::title(ui, "Mouse e temporização", Some("From truekeys.ini; Salvar on the Bindings tab writes them."));
                for (section, key, label, note, lo, hi, whole) in OPTION_ROWS {
                    let current = if *section == "mouse" { ed.model.mouse_option(key) } else { ed.model.option(key) }.unwrap_or("").to_string();
                    let mut set = None;
                    theme::row(ui, label, Some(note), |ui| set = number_field(ui, key, &current, *lo, *hi, *whole));
                    if let Some(val) = set {
                        let (s, k) = (*section, *key);
                        ed.edit(shared, |d| ops::set_option(d, s, k, &val));
                    }
                }
                theme::divider(ui);
                let mut log = ed.model.option("log").is_some_and(|v| v.eq_ignore_ascii_case("on"));
                theme::row(ui, "Gerar registro durante o jogo", Some("Útil para relatar problemas. Desativado, economiza processamento e espaço em disco."), |ui| {
                    if theme::toggle(ui, &mut log).changed() {
                        let val = if log { "on" } else { "off" };
                        ed.edit(shared, |d| ops::set_option(d, "options", "log", val));
                    }
                });
            });
            theme::card().show(&mut cols[1], |ui| {
                ui.set_width(ui.available_width());
                theme::title(ui, "Arquivos", Some("Seus controles em um arquivo truekeys.ini."));
                theme::row(ui, "A truekeys.ini file", Some("Open one, or save yours elsewhere."), |ui| {
                    if ui.button("Exportar…").clicked() {
                        if let Some(path) = rfd::FileDialog::new().set_file_name("truekeys.ini").save_file() {
                            match std::fs::write(&path, &ed.text) {
                                Ok(()) => shared.toast(format!("Exportado para {}.", path.display()), true),
                                Err(e) => shared.toast(format!("Não foi possível exportar: {e}"), false),
                            }
                        }
                    }
                    if ui.button("Abrir…").clicked() {
                        if let Some(path) = rfd::FileDialog::new().add_filter("truekeys.ini", &["ini", "txt"]).pick_file() {
                            match crate::app::files::read_text(&path) {
                                Some(t) => {
                                    ed.set_text(t);
                                    shared.toast("Opened: review it on the Bindings tab, then Salvar.", true);
                                }
                                None => shared.toast("Não foi possível ler esse arquivo.", false),
                            }
                        }
                    }
                });
            });
        });
    }
}

/// Salvars bindings as a file to share (a save dialog for `<name>.ini`).
pub fn export_dialog(shared: &mut Shared, name: &str, text: Option<&str>) {
    let Some(text) = text else { return };
    let file: String = name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    if let Some(path) = rfd::FileDialog::new().add_filter("truekeys preset", &["ini"]).set_file_name(format!("{}.ini", file.trim())).save_file() {
        match std::fs::write(&path, share::export_text(name, text)) {
            Ok(()) => shared.toast(format!("Salvard {}: share it, and anyone can import it.", path.display()), true),
            Err(e) => shared.toast(format!("Não foi possível salvar: {e}"), false),
        }
    }
}

/// A truekeys.ini section in plain words (the state it is, or its name).
fn section_label(section: &str) -> String {
    match section {
        "native" => "Tecla nativas".into(),
        "options" => "Opções".into(),
        "mouse" => "Mouse".into(),
        "groups" => "Grupos".into(),
        "common" => "Todos os estados".into(),
        s => STATES.iter().find(|st| st.sections[0] == s).map_or_else(|| format!("[{s}]"), |st| st.label.to_string()),
    }
}

/// ([section], key, label, note, lowest, highest, whole numbers only) for the Mouse e temporização card.
#[allow(clippy::type_complexity)]
const OPTION_ROWS: &[(&str, &str, &str, &str, f64, f64, bool)] = &[
    ("mouse", "sensitivity", "Sensibilidade do mouse", "1 é o padrão; valores maiores aumentam a velocidade (de 0,05 a 10).", 0.05, 10.0, false),
    ("options", "tap_ms", "Duração do toque (ms)", "Por quanto tempo uma ação de toque fica pressionada.", 10.0, 5000.0, true),
    ("options", "hold_ms", "Duração da pressão (ms)", "Pressionar por mais tempo que isso será considerado uma pressão contínua.", 10.0, 5000.0, true),
];

/// A number box: what is typed stays until Enter or a click elsewhere, then it is checked and held
/// between `lo` and `hi`; the new value (as written in the file) when it changed. Arrow up / down
/// steps it.
fn number_field(ui: &mut egui::Ui, key: &str, current: &str, lo: f64, hi: f64, whole: bool) -> Option<String> {
    let id = egui::Id::new(("number-field", key));
    let mut draft: String = ui.memory(|m| m.data.get_temp::<String>(id)).unwrap_or_else(|| current.to_string());
    let r = ui.add(egui::TextEdit::singleline(&mut draft).id(id.with("edit")).desired_width(110.0).horizontal_align(egui::Align::Center));
    let format = |v: f64| if whole { format!("{}", v.round() as i64) } else { let t = format!("{v:.2}"); let t = t.trim_end_matches('0'); if t.ends_with('.') { format!("{t}0") } else { t.to_string() } };
    let step = if whole { 10.0 } else { 0.05 };
    let mut out = None;
    if r.has_focus() {
        let (up, down) = ui.input(|i| (i.key_pressed(egui::Tecla::ArrowUp), i.key_pressed(egui::Tecla::ArrowDown)));
        if up || down {
            if let Ok(v) = draft.trim().parse::<f64>() {
                draft = format((v + if up { step } else { -step }).clamp(lo, hi));
            }
        }
        ui.memory_mut(|m| m.data.insert_temp(id, draft));
    } else if r.lost_focus() {
        ui.memory_mut(|m| m.data.remove::<String>(id));
        match draft.trim().parse::<f64>() {
            Ok(v) if v.is_finite() => {
                let val = format(v.clamp(lo, hi));
                if val != current.trim() {
                    out = Some(val);
                }
            }
            _ => {} // not a number: the old value stays
        }
    }
    if r.hovered() || r.has_focus() {
        r.on_hover_text(format!("De {} a {}; pressione Enter para definir ou use as setas para ajustar", format(lo), format(hi)));
    }
    out
}

/// One game action: the catalogue's label and its name; what truekeys knows of it on hover.
fn action_name(ui: &mut egui::Ui, name: &str, size: f32) {
    let info = actions::find(name);
    let label = info.map_or_else(|| crate::editor::labels::prettify(name), |i| i.label.clone());
    let r = ui.label(RichText::new(label).size(size).color(theme::TEXT));
    ui.label(RichText::new(info.map_or(name, |i| i.name.as_str())).monospace().size(11.0).color(theme::FAINT));
    if info.is_some_and(|i| i.control == actions::GameControl::None) {
        ui.label(RichText::new("não há controle correspondente no jogo: não faz nada").size(11.5).color(theme::WARN));
    }
    if let Some(p) = info.map(|i| i.purpose.as_str()).filter(|p| !p.is_empty()) {
        r.on_hover_text(p);
    }
}

/// A row's name in plain words.
fn row_label(row: &model::Row) -> String {
    match &row.kind {
        model::RowKind::Action(a) => crate::editor::labels::prettify(a),
        model::RowKind::Group { label, .. } => label.clone(),
        model::RowKind::Also(_) => "Mais ações do jogo nesta tecla".into(),
        model::RowKind::Note(n) => n.clone(),
        model::RowKind::Blocked => "Nada".into(),
    }
}

fn row_title(ui: &mut egui::Ui, row: &model::Row) {
    match &row.kind {
        model::RowKind::Action(a) => action_name(ui, a, 14.5),
        model::RowKind::Group { word, .. } => {
            ui.label(RichText::new(row_label(row)).size(14.5).color(theme::TEXT));
            ui.label(RichText::new(word).monospace().size(11.0).color(theme::FAINT)).on_hover_text("Um grupo do truekeys: uma tecla controla várias ações do jogo que representam a mesma direção");
        }
        model::RowKind::Also(_) => {
            ui.label(RichText::new("Mais ações do jogo nesta tecla").size(14.5).color(theme::TEXT))
                .on_hover_text("O jogo associava estas ações ao mesmo botão do controle da ação principal desta tecla, para outros avisos e minijogos. O truekeys as mantém aqui para que esses avisos também funcionem pelo teclado. Abra a lista para movê-las ou removê-las.");
        }
        model::RowKind::Note(n) => {
            let r = ui.label(RichText::new(n).size(14.5).color(theme::TEXT));
            if let model::RowSrc::Option { name } = &row.src {
                ui.label(RichText::new(name).monospace().size(11.0).color(theme::FAINT));
                if let Some((_, _, about)) = model::KEY_OPTIONS.iter().find(|(n, _, _)| n == name) {
                    r.on_hover_text(*about);
                }
            }
        }
        model::RowKind::Blocked => {
            ui.label(RichText::new("Nada here").size(14.5).color(theme::MUTED)).on_hover_text("A linha deste estado foi deixada vazia de propósito, para que as seções principais não atribuam uma função a esta tecla.");
        }
    }
}

/// Small tags: when it fires and how the key gets there.
fn row_tags(row: &model::Row) -> Vec<String> {
    let mut t = Vec::new();
    if !row.when.is_empty() {
        t.push(row.when.clone());
    }
    match &row.src {
        model::RowSrc::Native => t.push("tecla nativa".into()),
        model::RowSrc::Hidden { key } => t.push(format!("pela tecla oculta {key}")),
        model::RowSrc::Line { section, inherited: true, .. } => t.push(format!("da seção [{section}]")),
        model::RowSrc::Line { .. } => {}
        model::RowSrc::Option { .. } => t.push("Tecla do truekeys".into()),
    }
    t
}

fn remove_hint(row: &model::Row) -> String {
    match &row.src {
        model::RowSrc::Native => "Remove esta ação da linha [native] desta tecla (o jogo lê essa configuração ao iniciar)".into(),
        model::RowSrc::Hidden { key } => format!("Remove da tecla oculta {key}: todas as teclas que acionam {key} perderão esta ação"),
        model::RowSrc::Line { section, inherited: true, .. } => format!("Remove a ação desta tecla apenas neste estado; [{section}] permanece igual"),
        model::RowSrc::Line { .. } => "Remove a ação desta tecla neste estado".into(),
        model::RowSrc::Option { name } => format!("Turns the {} off: it has no key until you give it one (Add action on any key)", ops::option_label(name).to_lowercase()),
    }
}

fn count_label(name: &str, n: usize) -> String {
    if n == 0 { name.to_string() } else { format!("{name} ({n})") }
}

pub fn cat_color(c: Category) -> Color32 {
    let [r, g, b] = c.rgb();
    Color32::from_rgb(r, g, b)
}

/// Text wrapped to at most `rows` rows of `width`, ending in "…" when it doesn't fit.
fn one_line(ui: &egui::Ui, text: String, size: f32, color: Color32, width: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text, egui::FontId::proportional(size), color, width.max(10.0));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    ui.fonts(|f| f.layout_job(job))
}

/// A label short enough for a keycap: the first of "a / b / c", without "(…)", "Espaço de arma 3"
/// as "Slot 3", "Funciona como C (…)" as "As C", and without the leading context word of the game's name
/// ("Veículo horn" as "Horn": the state says it). The drawer and the hover show the whole label.
fn cap_label(label: &str) -> String {
    let mut s = label.to_string();
    for p in ["Veículo ", "Menu do jogo ", "Menu ", "Minijogo ", "Roda "] {
        if let Some(r) = s.strip_prefix(p).filter(|r| !r.is_empty()) {
            let mut ch = r.chars();
            s = ch.next().map(|f| f.to_uppercase().chain(ch).collect()).unwrap_or_default();
            break;
        }
    }
    if let Some(i) = s.find(" (") {
        s.truncate(i);
    }
    if let Some(i) = s.find(" / ") {
        s.truncate(i);
    }
    if let Some(rest) = s.strip_prefix("Espaço de arma ") {
        return format!("Espaço {rest}");
    }
    if let Some(rest) = s.strip_prefix("Funciona como ") {
        return format!("Como {rest}");
    }
    s
}

/// Like [`one_line`], but a word wider than `width` makes the text smaller
/// instead of breaking the word (down to 7 px).
fn fitted(ui: &egui::Ui, text: String, size: f32, color: Color32, width: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    // Each size measured (glyphs snap to pixels, so widths don't scale evenly at small sizes).
    let widest = |sz: f32| text.split_whitespace().map(|w| ui.fonts(|f| f.layout_no_wrap(w.to_string(), egui::FontId::proportional(sz), color).size().x)).fold(0.0_f32, f32::max);
    let mut sz = size;
    while sz > 7.0 && widest(sz) > width - 1.0 {
        sz -= 0.5;
    }
    one_line(ui, text, sz, color, width, rows)
}

/// A sidebar item: text, a count of issues, a filled background when selected.
fn side_item(ui: &mut egui::Ui, text: &str, selected: bool, issues: usize) -> egui::Response {
    let h = 32.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, CornerRadius::same(8), theme::CAP);
        p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(0.0, 8.0), Vec2::new(3.0, h - 16.0)), CornerRadius::same(2), theme::ACCENT);
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(8), theme::RAISED);
    }
    p.text(rect.left_center() + Vec2::new(14.0, 0.0), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(14.0), if selected { theme::TEXT } else { theme::MUTED });
    if issues > 0 {
        let c = rect.right_center() - Vec2::new(16.0, 0.0);
        p.circle_filled(c, 9.0, theme::WARN.gamma_multiply(0.2));
        p.text(c, egui::Align2::CENTER_CENTER, issues.to_string(), egui::FontId::proportional(11.0), theme::WARN);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A coloured strip with a message and optional buttons.
fn banner(ui: &mut egui::Ui, color: Color32, text: &str, buttons: Option<&mut dyn FnMut(&mut egui::Ui)>) {
    egui::Frame::new().fill(color.gamma_multiply(0.12)).stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.4))).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(text).color(theme::TEXT)).wrap());
            if let Some(b) = buttons {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| b(ui));
            }
        });
    });
}
