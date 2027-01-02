//! The Bindings tab: player states in a sidebar, the keyboard and mouse in the middle (each key
//! shows what it does in the chosen state), and a drawer at the bottom with the selected key's
//! functions, the file's issues and its changes. Click a function's "Change", then press the new
//! key; drag a key onto another to swap them. Save writes the game's truekeys.ini (safely, see
//! app::engine).

use crate::i18n::tr;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use super::{theme, Shared};
use crate::editor::doc::{self, Doc};
use crate::editor::keys::{self, key_label};
use crate::editor::labels::Category;
use crate::editor::model::{self, Model, State, View, WarnKind, Warning, STATES};
use crate::editor::ops::AddTo;
use crate::app::share;
use crate::editor::{actions, layout, ops, presets, vehicle};

// Limit routine disk checks during live repaints. Save results and folder
// switches still go through the editor's normal sync path immediately.
const FILE_CHECK_INTERVAL: Duration = Duration::from_millis(500);

/// Keycaps use canonical names. Resolve the runtime's virtual key codes once for all layouts.
static LIVE_CODES: LazyLock<HashMap<&'static str, u16>> = LazyLock::new(|| {
    keys::all_keys().iter()
        .filter_map(|key| super::live::code(key).map(|code| (key.as_str(), code)))
        .collect()
});

/// Diffing is quadratic. Cache the visible hunks by both inputs so the
/// display never needs to participate in saves, reloads or undo history.
#[derive(Default)]
struct DiffCache {
    base: String,
    text: String,
    hunks: Vec<Vec<doc::DiffLine>>,
}

impl DiffCache {
    fn changes(&mut self, base: &str, text: &str) -> &[Vec<doc::DiffLine>] {
        if base != self.base || text != self.text {
            base.clone_into(&mut self.base);
            text.clone_into(&mut self.text);
            self.hunks = if base == text { Vec::new() } else { doc::diff_hunks(base, text, 1) };
        }
        &self.hunks
    }
}

/// The pending banner can be visible on every repaint. Recheck the two
/// documents only when either changes, and translate the result at display time.
#[derive(Default)]
struct WaitingCache {
    live: String,
    target: String,
    count: Option<usize>,
}

impl WaitingCache {
    /// None means all changes wait together.
    fn count(&mut self, live: &str, target: &str) -> Option<usize> {
        if self.live != live || self.target != target {
            let (added, removed) = crate::editor::swap::native_diff(live, target);
            self.count = (!crate::editor::swap::wait_together(live, target, &added, &removed))
                .then_some(added.len() + removed.len());
            live.clone_into(&mut self.live);
            target.clone_into(&mut self.target);
        }
        self.count
    }
}

/// The file being edited and its history.
struct Editor {
    doc: Doc,
    text: String,
    model: Model,
    warnings: Vec<Warning>,
    /// The live file, used to detect external writes even while native changes wait.
    base: String,
    /// Only replace a waiting draft this editor restored, saved or reviewed.
    queued: Option<String>,
    /// A saved native edit can be newer than the live file.
    using_queue: bool,
    /// When the game's file was last read, to notice changes made outside the app.
    stamp: Option<SystemTime>,
    undo: Vec<String>,
    redo: Vec<String>,
    default_model: Model,
    views: BTreeMap<(&'static str, Option<&'static str>), Arc<Board>>,
}

/// Reused until a binding or language changes. Live repaints only need to
/// look up the keys, even while the drawer or a drag is editing the model.
struct Board {
    view: View,
    changed: BTreeSet<String>,
    numpad_used: bool,
    terms: OnceLock<HashMap<&'static str, KeyTerms>>,
}

impl Editor {
    fn new(text: String, stamp: Option<SystemTime>) -> Editor {
        let doc = Doc::parse(&text);
        let model = Model::build(&doc);
        let warnings = model::warnings(&model);
        let default_model = Model::build(&Doc::parse(crate::editor::default_ini()));
        Editor { doc, model, warnings, base: text.clone(), queued: None, using_queue: false, text, stamp, undo: Vec::new(), redo: Vec::new(), default_model, views: BTreeMap::new() }
    }

    fn saved_text(&self) -> &str {
        self.queued.as_deref().filter(|_| self.using_queue).unwrap_or(&self.base)
    }

    fn dirty(&self) -> bool {
        self.text != self.saved_text()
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

    fn board(&mut self, state: &'static State) -> &Arc<Board> {
        self.board_for(state, None)
    }

    fn board_for(&mut self, state: &'static State, base: Option<&'static str>) -> &Arc<Board> {
        self.views.entry((state.id, base)).or_insert_with(|| {
            let view = model::live_view(&self.model, state, base);
            let default = model::live_view(&self.default_model, state, base);
            // Include keys removed from the default as well as new bindings.
            let changed = view.keys.keys()
                .chain(default.keys.keys().filter(|k| !view.keys.contains_key(*k)))
                .filter(|k| model::slot_sig(view.keys.get(*k)) != model::slot_sig(default.keys.get(*k)))
                .cloned().collect();
            let numpad_used = view.keys.iter().any(|(k, s)| k.starts_with("Num") && !s.controls.is_empty());
            Arc::new(Board { view, changed, numpad_used, terms: OnceLock::new() })
        })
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
    Key,
    Issues,
    Changes,
}

/// Waiting for a key press.
#[derive(Clone)]
enum Capture {
    /// The new key for one thing `from` does (a row of the key panel).
    Row { row: model::Row, from: String },
    /// Everything `from` does here moves to the new key.
    WholeKey { from: String },
}

pub struct BindingsTab {
    live: super::live::Live,
    ed: Option<Editor>,
    load_error: Option<String>,
    loaded_folder: String,
    loaded_generation: u64,
    loaded_profile: String,
    next_file_check: Instant,
    waiting: WaitingCache,
    saved_diff: DiffCache,
    default_diff: DiffCache,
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
    /// Key being dragged on the board, and its picture following the pointer.
    drag: Option<String>,
    ghost: Option<Ghost>,
    picker: Option<Picker>,
    /// "Save as a new preset": the name so far.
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
    /// Keep edits made after Save, even an undo back to the previous base.
    saving: bool,
}

/// Match the same actions the key's drawer lists, including internal keys, groups
/// and folded actions. Index each board only on its first non-empty search.
struct KeyTerms {
    text: String,
    actions: Vec<u16>,
}

impl KeyTerms {
    fn new(model: &Model, key: &str, slot: Option<&model::Slot>) -> Self {
        let mut labels = vec![key.to_owned(), key_label(key)];
        let mut actions = Vec::new();
        if let Some(slot) = slot {
            for c in &slot.controls {
                labels.push(c.label.clone());
                labels.extend(c.words.iter().cloned());
            }
            for row in model::key_rows(model, slot) {
                let members = match row.kind {
                    model::RowKind::Action(name) => vec![name],
                    model::RowKind::Group { label, members, .. } => {
                        labels.push(label);
                        members
                    }
                    model::RowKind::Also(members) => members,
                    _ => continue,
                };
                for name in members {
                    if let Some(a) = actions::find(&name) {
                        actions.push(a.index);
                        labels.push(a.name.clone());
                        labels.push(a.display_label().to_owned());
                    } else {
                        labels.push(name);
                    }
                }
            }
        }
        Self { text: labels.join("\n").to_lowercase(), actions }
    }
}

struct KeySearch<'a> {
    text: String,
    action: Option<u16>,
    terms: Option<&'a HashMap<&'static str, KeyTerms>>,
}

impl<'a> KeySearch<'a> {
    fn new(query: &str, board: &'a Board, model: &Model) -> Self {
        let text = query.trim().to_lowercase();
        let action = if text.is_empty() { None } else { actions::find(&text).map(|a| a.index) };
        let terms = (!text.is_empty()).then(|| board.terms.get_or_init(|| {
            keys::all_keys().iter().map(|key| {
                (key.as_str(), KeyTerms::new(model, key, board.view.keys.get(key)))
            }).collect()
        }));
        Self { text, action, terms }
    }

    fn matches(&self, key: &str) -> bool {
        self.terms.is_none_or(|index| index.get(key).is_some_and(|terms| {
            terms.text.contains(&self.text) || self.action.is_some_and(|id| terms.actions.contains(&id))
        }))
    }
}

impl BindingsTab {
    pub fn new() -> Self {
        #[allow(unused_mut)]
        let mut t = BindingsTab {
            live: Default::default(),
            ed: None,
            load_error: None,
            loaded_folder: String::new(),
            loaded_generation: u64::MAX,
            loaded_profile: String::new(),
            next_file_check: Instant::now(),
            waiting: WaitingCache::default(),
            saved_diff: DiffCache::default(),
            default_diff: DiffCache::default(),
            state: &STATES[0],
            selected: None,
            search: String::new(),
            drawer: Drawer::Key,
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
            saving: false,
        };
        // Debug builds, for snapshots: TRUEKEYS_SNAPSHOT_STATE=<state id>, TRUEKEYS_SNAPSHOT_KEY=<key>.
        #[cfg(debug_assertions)]
        {
            if let Some(s) = std::env::var("TRUEKEYS_SNAPSHOT_STATE").ok().and_then(|s| model::state(&s)) {
                t.state = s;
            }
            t.selected = std::env::var("TRUEKEYS_SNAPSHOT_KEY").ok();
            match std::env::var("TRUEKEYS_SNAPSHOT_DRAWER").as_deref() {
                Ok("issues") => t.drawer = Drawer::Issues,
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
                t.save_as = Some(tr("Driving").into());
            }
            if let (Ok(_), Some(k)) = (std::env::var("TRUEKEYS_SNAPSHOT_CAPTURE"), t.selected.clone()) {
                t.capture = Some(Capture::WholeKey { from: k });
            }
        }
        t
    }

    pub fn refresh_display(&mut self) {
        if let Some(ed) = &mut self.ed {
            ed.default_model = Model::build(&Doc::parse(crate::editor::default_ini()));
            ed.rebuild(); // Rebuild labels/diagnostics, not the undo stack or the source text.
        }
    }

    pub fn dirty(&self) -> bool {
        self.ed.as_ref().is_some_and(Editor::dirty)
    }

    /// Keeps the editor in step with the game's truekeys.ini: loads it, reloads it after a save or
    /// a profile switch, and notices outside changes.
    pub fn sync(&mut self, shared: &mut Shared) {
        let now = Instant::now();
        if now < self.next_file_check
            && self.loaded_folder == shared.settings.game_folder.trim()
            && self.loaded_generation == shared.ini_generation
            && self.loaded_profile == shared.settings.active_profile
            && self.ed.as_ref().is_some_and(|ed| ed.stamp.is_some())
        {
            return;
        }
        self.next_file_check = now + FILE_CHECK_INTERVAL;
        self.loaded_profile.clone_from(&shared.settings.active_profile);
        let folder = shared.settings.game_folder.trim().to_string();
        let Some(path) = shared.settings.ini_path() else {
            self.ed = None;
            self.load_error = None;
            return;
        };
        let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let saved_ours = folder == self.loaded_folder && self.ed.is_some();
        if !saved_ours || shared.ini_generation != self.loaded_generation {
            let written = shared.last_outcome.as_ref().and_then(|out| out.written.as_ref())
                .filter(|(p, _)| *p == path).map(|(_, live)| live);
            // A game exit can start the queued native write in the same tick. Finish
            // the first save against its own result, then check disk when the next one finishes.
            let current = if saved_ours && shared.busy() {
                let Some(live) = written else { return };
                Some(live.clone())
            } else {
                crate::app::files::read_text(&path)
            };
            let saving = self.saving;
            // Keep a native edit undone during the hand-off, even when the resulting
            // draft happens to equal the intermediate live file.
            self.saving = saving && shared.busy() && shared.last_outcome.as_ref().is_some_and(|out| out.staged.is_some());
            self.loaded_folder = folder;
            self.loaded_generation = shared.ini_generation;
            let saved = shared.last_outcome.as_ref().filter(|o| written.is_some() && o.error.is_none() && !o.rolled_back);
            match current {
                Some(text) => {
                    // After our own save: keep the history, take the file as the new base.
                    if let (true, Some(ed)) = (saved_ours, self.ed.as_mut()) {
                        let reload = !saving && !ed.dirty();
                        if let Some(out) = saved {
                            // A switch can leave [native] on disk unchanged. Edit the complete
                            // preset, but never accept a pending edit this tab didn't see.
                            let matches = written == Some(&text);
                            ed.queued = out.staged.as_ref().filter(|draft| {
                                saving || (matches && (reload || ed.text == **draft))
                            }).cloned();
                            ed.using_queue = matches && ed.queued.is_some();
                        } else if ed.base != text {
                            ed.using_queue = false;
                        }
                        if reload || ed.text == text {
                            self.outside_change = false;
                            ed.base = text;
                            if reload && ed.text != ed.saved_text() {
                                ed.text = ed.saved_text().to_owned();
                                ed.rebuild();
                            }
                            self.load_error = None;
                        } else {
                            // A second writer can replace the file before we collect the save result.
                            if text != *written.unwrap_or(&ed.base) {
                                self.outside_change = true;
                            }
                            ed.base = text;
                        }
                        ed.stamp = stamp;
                        return;
                    }
                    self.outside_change = false;
                    // A subsequent edit must build on the user's waiting native keys, not
                    // silently cancel them by saving a second copy of the live file.
                    let waiting = shared.last_poll.as_ref()
                        .filter(|p| shared.running && p.folder == self.loaded_folder)
                        .and_then(|p| p.waiting.as_ref())
                        .filter(|p| p.matches(&text));
                    self.ed = Some(if let Some(p) = waiting {
                        let mut ed = Editor::new(p.text.clone(), stamp);
                        ed.queued = Some(std::mem::replace(&mut ed.base, text));
                        ed.using_queue = true;
                        ed
                    } else {
                        Editor::new(text, stamp)
                    });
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
                    if saved_ours && (saving || self.dirty()) {
                        return; // Keep the draft and its history available for a retry.
                    }
                    self.ed = None;
                    self.load_error = Some(if path.parent().is_some_and(|p| p.is_dir()) {
                        tr("There's no truekeys.ini in the game folder yet. Install truekeys (Install tab), or start the game once: truekeys writes the default file.").into()
                    } else {
                        tr("The game folder can't be read. Choose it again on the Install tab.").into()
                    });
                }
            }
            return;
        }
        // The worker can replace the file before finish_job runs. The next generation
        // will compare the final file with the worker's actual write, including live saves.
        if shared.busy() {
            return;
        }
        // Changed outside the app (an editor, the game writing its default, another tool)?
        if let Some(ed) = self.ed.as_mut() {
            if let Some(saved) = ed.queued.as_ref().filter(|_| ed.using_queue) {
                if shared.last_poll.as_ref().and_then(|p| p.waiting.as_ref()).is_none_or(|p| p.text != *saved) {
                    ed.using_queue = false; // The on-disk queue disappeared. Keep the visible draft for retry.
                }
            }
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
                            shared.toast(tr("truekeys.ini changed outside the app: loaded the new file."), true);
                        }
                        ed.using_queue = false;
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
        let Some(ed) = self.ed.as_mut() else { return };
        // A second window can finish its pending write before our next poll.
        if let Some(live) = shared.settings.ini_path().and_then(|p| crate::app::files::read_checked(&p).ok()) {
            if live != ed.base && live != ed.text {
                ed.base = live;
                ed.using_queue = false;
                self.outside_change = true;
            }
        }
        if self.outside_change {
            return shared.toast(tr("truekeys.ini was changed outside the app while you had unsaved changes here."), false);
        }
        let previous = match shared.waiting() {
            Ok(entry) => entry.map(|p| p.text),
            Err(e) => return shared.toast(tr_format!("Couldn't read the waiting bindings ({e}).", e = e), false),
        };
        if previous.is_some() && previous != ed.queued {
            shared.toast(tr("The waiting bindings changed outside the app."), false);
            return;
        }
        match shared.active_preset() {
            Some((id, name, false)) => {
                // Older settings can still name a preset from a different game folder.
                // The draft stays editable. A second Save will target this game only.
                let Some(update) = shared.profiles.update(&id).filter(|p| {
                    p.matches(ed.saved_text()) || ed.queued.as_ref().is_some_and(|q| p.matches(q))
                }) else {
                    shared.set_selection(shared.settings.game_folder.clone(), String::new());
                    return shared.toast(tr("The preset no longer matches and was deselected. Review your bindings before saving again."), false);
                };
                shared.start_save(ed.text.clone(), &name, Some(id), None, previous, Some(update));
            }
            _ => shared.start_save(ed.text.clone(), tr("Bindings"), None, None, previous, None),
        }
        self.saving = shared.busy();
    }

    pub(super) fn saved_for_close(&self, shared: &Shared) -> bool {
        let (Some(ed), Some(out)) = (&self.ed, &shared.last_outcome) else { return false };
        if self.outside_change || out.preset_warning.is_some() || !out.describe().1 {
            return false;
        }
        // A live save may be complete even though [native] still differs from the live file.
        match &out.staged {
            Some(text) => *text == ed.text && shared.pending().as_ref() == Some(text),
            None => !ed.dirty(),
        }
    }

    /// Opens "Save as a new preset".
    pub fn ask_save_as(&mut self) {
        self.save_as = Some(String::new());
    }

    /// The Preset menu: your presets, the built-in ones, save as new, manage.
    fn preset_menu(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let active = shared.active_preset();
        let dirty = self.dirty();
        let edited = |name: &str| if dirty { tr_format!("{name} (edited)", name = name) } else { name.to_string() };
        let shown = match &active {
            Some((_, name, _)) => edited(name),
            None => tr("No preset").to_string(),
        };
        let active_id = active.as_ref().map(|a| a.0.clone()).unwrap_or_default();
        let mut pick: Option<String> = None;
        egui::ComboBox::from_id_salt("preset-menu").width(230.0).height(420.0).selected_text(RichText::new(shown).color(theme::TEXT)).show_ui(ui, |ui| {
            ui.label(RichText::new(tr("YOUR PRESETS")).size(11.0).color(theme::FAINT));
            if shared.profiles.list.is_empty() {
                ui.label(theme::muted(tr("None yet")));
            }
            for p in shared.profiles.list.clone() {
                let text = if p.hotkey.is_empty() { p.name.clone() } else { format!("{}    {}", p.name, p.hotkey) };
                if ui.selectable_label(active_id == p.id, text).clicked() {
                    pick = Some(p.id.clone());
                }
            }
            ui.separator();
            ui.label(RichText::new(tr("BUILT IN")).size(11.0).color(theme::FAINT));
            for p in presets::PRESETS {
                let id = format!("builtin:{}", p.id);
                if ui.selectable_label(active_id == id, tr(p.label)).on_hover_text(tr(p.description)).clicked() {
                    pick = Some(id);
                }
            }
            ui.separator();
            if ui.selectable_label(false, tr("Save as a new preset…")).clicked() {
                self.save_as = Some(String::new());
            }
            ui.separator();
            if ui.selectable_label(false, tr("Import a preset…")).on_hover_text(tr("Add a preset someone shared (a .ini file). You can also drop the file on this window.")).clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter(tr("truekeys preset"), &["ini", "txt"]).pick_file() {
                    self.open_import(&path, shared);
                }
            }
            if ui.selectable_label(false, tr("Export to share…")).on_hover_text(tr("Save the bindings shown here as a file to share. Anyone can import it, on any truekeys version.")).clicked() {
                export_dialog(shared, active.as_ref().map_or(tr("My truekeys keys"), |a| a.1.as_str()), self.ed.as_ref().map(|e| e.text.as_str()));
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
        let Ok(raw) = crate::app::files::read_checked(path) else {
            shared.toast(tr_format!("Couldn't read {}.", path.display()), false);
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
            ui.label(RichText::new(tr("Import a preset")).size(18.0).strong());
            let made = match (&inc.made_with, &inc.from) {
                (Some(v), _) if v == share::VERSION => tr_format!("Made with truekeys {v}, this version.", v = v),
                (Some(v), _) => tr_format!("Made with truekeys {v}. Brought up to this version's defaults: its own changes stay, newer default fixes come in.", v = v),
                (None, Some(_)) => tr("Made with an earlier truekeys. Brought up to this version's defaults: its own changes stay, newer default fixes come in.").to_string(),
                (None, None) => tr("Based on this version's defaults.").to_string(),
            };
            ui.label(theme::muted(made));
            ui.add_space(10.0);
            ui.label(RichText::new(tr("Name")).color(theme::MUTED).size(13.0));
            ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY).margin(egui::vec2(10.0, 8.0)));
            ui.add_space(10.0);
            let n = inc.changed_keys();
            ui.label(RichText::new(if n == 0 { tr("Changes: none, these are the default bindings").to_string() } else { tr_format!("Changes from the default bindings: {n} key{}", if n == 1 { "" } else { "s" }, n = n) }).color(theme::TEXT).size(14.0));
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
                ui.label(RichText::new(tr_format!("{} line{} truekeys will skip:", inc.problems.len(), if inc.problems.len() == 1 { "" } else { "s" })).color(theme::WARN).size(13.0));
                for p in inc.problems.iter().take(4) {
                    ui.label(RichText::new(p).color(theme::MUTED).size(12.5));
                }
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let ok = !name.trim().is_empty() && !shared.busy();
                if ui.add_enabled(ok, theme::primary(tr("Add and use"))).on_hover_text(tr("Add it to your presets and put it in the game")).clicked() {
                    done = Some(true);
                }
                if ui.add_enabled(!name.trim().is_empty(), egui::Button::new(tr("Add to my presets"))).clicked() {
                    done = Some(false);
                }
                if ui.button(tr("Cancel")).clicked() {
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
                    shared.toast(tr_format!("Added {} to your presets.", p.name), true);
                } else if self.dirty() {
                    // Unsaved changes here: ask first, as switching presets does.
                    self.switch_to = Some(p.id);
                } else {
                    shared.apply_profile(&p.id);
                }
            }
            Err(e) => shared.toast(tr_format!("Couldn't add the preset: {e}", e = e), false),
        }
    }

    /// The dialogs of the Preset menu: a name for a new preset; switching with unsaved changes.
    fn preset_dialogs(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        if let Some(name) = self.save_as.as_mut() {
            let mut done = None;
            let m = egui::Modal::new(egui::Id::new("save-as")).frame(egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0_f32, theme::LINE)).corner_radius(14).inner_margin(20)).show(ctx, |ui| {
                ui.set_width(400.0);
                ui.label(RichText::new(tr("Save as a new preset")).size(18.0).strong());
                ui.label(theme::muted(tr("Your current bindings become a preset of your own. It's put in the game too.")));
                ui.add_space(10.0);
                let r = ui.add(egui::TextEdit::singleline(name).hint_text(tr("Driving, Southpaw, My keys…")).desired_width(f32::INFINITY).margin(egui::vec2(10.0, 8.0)));
                r.request_focus();
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let ok = !name.trim().is_empty();
                    if ui.add_enabled(ok, theme::primary(tr("Save preset"))).clicked() || (ok && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                        done = Some(true);
                    }
                    if ui.button(tr("Cancel")).clicked() {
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
                            Err(e) => shared.toast(tr_format!("Couldn't save the preset: {e}", e = e), false),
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
                ui.label(RichText::new(tr("Switch preset?")).size(18.0).strong());
                ui.label(theme::muted(tr("Your bindings have unsaved changes. Switching puts the other preset in the game and drops them.")));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::primary(tr("Switch and drop changes"))).clicked() {
                        done = Some(true);
                    }
                    if ui.button(tr("Keep editing")).clicked() {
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
                        ed.set_text(ed.saved_text().to_owned());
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
        let save = ui.add_enabled(dirty && !shared.busy(), theme::primary(if shared.busy() { tr("Saving…") } else { tr("Save") })).on_hover_text(tr("Write truekeys.ini (Ctrl+S). A backup is taken first."));
        if ui.add_enabled(!ed.redo.is_empty(), egui::Button::new(tr("Redo"))).on_hover_text("Ctrl+Y").clicked() {
            ed.redo();
        }
        if ui.add_enabled(!ed.undo.is_empty(), egui::Button::new(tr("Undo"))).on_hover_text("Ctrl+Z").clicked() {
            ed.undo();
        }
        if dirty {
            ui.label(RichText::new(tr("Unsaved changes")).color(theme::WARN).size(13.0));
        }
        if save.clicked() {
            self.save(shared);
        }
        ui.add_space(6.0);
        self.preset_menu(ui, shared);
        ui.label(RichText::new(tr("Preset")).color(theme::FAINT).size(13.0));
    }

    pub fn ui(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        self.sync(shared);
        let mut switched = false;
        // Detach from the old game even when the new folder has no bindings.
        let session = self.ed.as_ref().and(shared.presence().live());
        if let Some(id) = self.live.poll(ctx, session) {
            if self.state.id != id && self.drag.is_none() && self.capture.is_none() && self.picker.is_none() && !self.dirty() {
                if let Some(state) = model::state(id) {
                    self.state = state;
                    switched = true;
                    self.selected = None;
                    self.expanded.clear();
                }
            }
        }
        self.shortcuts(ctx, shared);
        if self.ed.is_none() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ctx, |ui| {
                super::page(ui, 560.0, |ui| {
                    ui.add_space(ui.available_height() * 0.18);
                    theme::card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        theme::title(ui, tr("No bindings to edit yet"), None);
                        ui.label(theme::muted(self.load_error.clone().unwrap_or_else(|| tr("Pick the game folder first. Your key bindings show up here once truekeys is installed.").into())));
                        ui.add_space(10.0);
                        self.waiting_notice(ui, shared);
                        if ui.add(theme::primary(tr("Go to Install"))).clicked() {
                            shared.show_install = true;
                        }
                    });
                });
            });
            return;
        }
        self.sidebar(ctx, switched);
        self.drawer(ctx, shared);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(24, 18))).show(ctx, |ui| {
            self.header(ui, shared);
            self.live_controls(ui, shared);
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
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y) || i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::S),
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

    fn sidebar(&mut self, ctx: &egui::Context, switched: bool) {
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
                        ui.label(RichText::new(tr(group).to_uppercase()).size(11.0).color(theme::FAINT).extra_letter_spacing(0.8));
                        ui.add_space(2.0);
                        for s in STATES.iter().filter(|s| s.group == group) {
                            let selected = std::ptr::eq(self.state, s);
                            let item = side_item(ui, tr(s.label), selected, issues.get(s.id).copied().unwrap_or(0));
                            if switched && selected {
                                item.scroll_to_me(None);
                            }
                            if item.clicked() {
                                self.state = s;
                                self.live.follow = false;
                            }
                        }
                        ui.add_space(14.0);
                    }
                });
            });
    }

    fn live_controls(&mut self, ui: &mut egui::Ui, shared: &Shared) {
        if self.live.available() {
            ui.horizontal_wrapped(|ui| {
                if ui.checkbox(&mut self.live.follow, tr("Follow game")).changed() && self.live.follow {
                    self.selected = None;
                    self.expanded.clear();
                }
                ui.checkbox(&mut self.live.highlight, tr("Highlight keys"))
                    .on_hover_text(tr("Includes unbound keys while the game has focus."));
                if self.live.connected() {
                    theme::pill(ui, tr("Live"), theme::GOOD);
                } else if shared.presence().waiting() {
                    theme::pill(ui, tr("Waiting for game"), theme::WARN);
                }
            });
        }
    }

    fn header(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let Some(ed) = self.ed.as_mut() else { return };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(tr(self.state.label)).size(22.0).strong().color(theme::TEXT));
                if let Some(n) = self.state.note.map(crate::i18n::tr) {
                    ui.label(RichText::new(n).color(theme::MUTED).size(13.0));
                }
            });
            let state = self.state;
            let compact = vehicle::compact(&ed.model);
            if matches!(state.id, "plane" | "heli") && !compact {
                let label = if presets::flight_on_letters(&ed.model, state.id) { tr("Use the numpad") } else { tr("Use IJKL") };
                if ui.button(label).on_hover_text(tr("Only this aircraft. I/K for pitch, J/L for roll.")).clicked() {
                    ed.edit(shared, |doc| presets::switch_flight_keys(doc, state));
                }
            }
            if matches!(state.id, "plane" | "heli" | "car" | "motorbike" | "bicycle" | "boat" | "passenger") {
                let (label, tip) = if compact {
                    (tr("Restore vehicle keys"), tr("Restore the numpad for vehicles. Keeps any aircraft already set to IJKL before the change."))
                } else {
                    (tr("No numpad for vehicles"), tr("I/K for lean and the arm, IJKL for flight, [ and ] for targets. Keeps GTA flight and motorbike controls."))
                };
                if ui.button(label).on_hover_text(tip).clicked() {
                    ed.edit(shared, vehicle::switch);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let n = ed.warnings.len();
                let (text, color) = if n == 0 { (tr("No issues").to_string(), theme::GOOD) } else { (tr_format!("{n} issue{}", if n == 1 { "" } else { "s" }, n = n), theme::WARN) };
                if theme::pill(ui, &text, color).interact(Sense::click()).on_hover_text(tr("Show the issues")).clicked() {
                    self.drawer = Drawer::Issues;
                    self.drawer_open = true;
                }
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(tr("Search actions or keys")).desired_width(240.0).margin(egui::vec2(10.0, 6.0)));
            });
        });
        self.waiting_notice(ui, shared);
        if self.outside_change {
            ui.add_space(8.0);
            let mut reload = false;
            banner(ui, theme::WARN, tr("truekeys.ini was changed outside the app while you had unsaved changes here."), Some(&mut |ui: &mut egui::Ui| {
                if ui.button(tr("Keep mine")).clicked() {
                    self.outside_change = false;
                }
                if ui.button(tr("Load the file")).clicked() {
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

    fn waiting_notice(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let Some(poll) = &shared.last_poll else { return };
        let mut review = None;
        let mut export = None;
        let ready = self.ed.is_some() && !self.dirty() && !shared.busy();
        let mut recover = |ui: &mut egui::Ui, note: &str, text: &str| {
            ui.add_space(8.0);
            ui.label(RichText::new(note).color(theme::WARN));
            if let Some(path) = shared.settings.ini_path() {
                ui.monospace(path.display().to_string());
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(ready, egui::Button::new(tr("Open for review"))).clicked() {
                    review = Some(text.to_owned());
                }
                if ui.button(tr("Export…")).clicked() {
                    export = Some(text.to_owned());
                }
            });
        };
        if let Some(p) = &poll.waiting {
            if let Some(ed) = self.ed.as_ref().filter(|ed| shared.busy() || (shared.running && ed.queued.as_ref() == Some(&p.text) && p.matches(&ed.base))) {
                ui.add_space(8.0);
                let message = if let Some(n) = self.waiting.count(&ed.base, &p.text) {
                    tr_format!("{n} native key change{} from \"{}\" will be written when the game closes (changing them mid-game can crash it).", if n == 1 { "" } else { "s" }, p.label, n = n)
                } else {
                    crate::app::engine::binding_wait(&p.label)
                };
                banner(ui, theme::ACCENT, &message, None);
            } else {
                recover(ui, tr("The waiting bindings were not applied. Review them before saving to this file."), &p.text);
            }
        }
        if let Some(text) = &poll.legacy {
            recover(ui, tr("An older pending.ini has no recorded game folder. Check the destination before saving."), text);
        }
        if let Some(text) = review {
            // The cache is for display only. Never open a replaced file or change the game here.
            if shared.pending().as_ref() == Some(&text) {
                if let Some(ed) = &mut self.ed {
                    ed.queued = Some(text.clone());
                }
                self.open_text(text);
            } else if crate::app::pending::legacy(&shared.data_dir).as_ref() == Some(&text) {
                self.open_text(text);
            } else {
                shared.toast(tr("The waiting bindings changed outside the app."), false);
            }
        }
        if let Some(text) = export {
            export_dialog(shared, "pending", Some(&text));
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
                ui.label(RichText::new(tr("Changed from the default")).color(theme::MUTED).size(12.0));
            });
            ui.label(RichText::new(tr("Faded label: comes from a parent section")).color(theme::FAINT).size(12.0));
        });
    }

    /// The keyboard, the navigation block, the numpad (when shown) and the mouse.
    fn board(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let state = self.state;
        let Some(ed) = self.ed.as_mut() else { return };
        let base = self.live.base_for(state.id).filter(|_| !ed.dirty());
        let board = Arc::clone(ed.board_for(state, base));
        let search = KeySearch::new(&self.search, &board, &ed.model);
        let numpad = self.show_numpad || board.numpad_used;
        let dvorak = shared.settings.dvorak_diagram;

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
            this.keycap(ui, shared, &board, key, text, rect.shrink(gap / 2.0), &search);
        };
        let mut place = |ui: &mut egui::Ui, this: &mut BindingsTab, rows: &[layout::Row], x0: f32| -> Pos2 {
            let mut y = origin.y;
            let mut far = Pos2::new(x0, origin.y);
            for row in rows {
                match row {
                    layout::Row::Gap => y += u * 0.3,
                    layout::Row::Keys(keys) => {
                        let mut x = x0;
                        for &k in *keys {
                            let k = if dvorak { k.dvorak() } else { k };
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
            cap(ui, self, key, tr(text), Rect::from_min_size(Pos2::new(mx, y), Vec2::new(col_w, h * 0.72)));
            y += h * 0.72;
        }
        max.y = max.y.max(y);
        max.x = mx + col_w;
        ui.allocate_rect(Rect::from_min_max(origin, max), Sense::hover());
        self.drag_ghost(ui);
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let label = |s: &str| RichText::new(s).color(theme::MUTED).size(12.0);
            if !board.numpad_used {
                ui.checkbox(&mut self.show_numpad, label(tr("Show the numpad")));
            }
            if ui.checkbox(&mut shared.settings.dvorak_diagram, label(tr("Show the US Dvorak keyboard diagram"))).changed() {
                shared.save_settings();
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn keycap(&mut self, ui: &mut egui::Ui, shared: &mut Shared, board: &Board, key: &str, cap: &str, rect: Rect, search: &KeySearch) {
        let slot = board.view.keys.get(key);
        let primary = slot.and_then(model::primary);
        let extra = slot.map_or(0, model::extra_count);
        let changed = board.changed.contains(key);
        let selected = self.selected.as_deref() == Some(key);
        let pressed = self.live.pressed_code(LIVE_CODES.get(key).copied());
        let id = ui.id().with(("cap", key));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        let matches = search.matches(key);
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
        let fill = if pressed { Color32::from_rgb(15, 102, 98) } else { fill };
        let edge = match (pressed, selected && !drop_target, bound) {
            (true, _, _) => Color32::from_rgb(97, 255, 217),
            (_, true, _) => theme::ACCENT,
            (_, _, true) => theme::CAP_EDGE,
            _ => theme::LINE,
        };
        let r = CornerRadius::same(7);
        p.rect(rect, r, fill.gamma_multiply(dim), Stroke::new(if pressed || selected && !drop_target { 2.0_f32 } else { 1.0_f32 }, edge.gamma_multiply(dim)), egui::StrokeKind::Inside);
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
        let name_color = if pressed { Color32::WHITE } else if bound { theme::MUTED } else { theme::CAP_OFF_TEXT };
        let label = primary.map(|c| {
            let color = if !pressed && (c.inherited || (c.alias && !c.internal_alias)) { theme::MUTED } else { theme::TEXT };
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
                ui.label(RichText::new(format!("{} · {}", key_label(key), tr(self.state.label))).strong());
                for c in s.controls.iter() {
                    ui.horizontal(|ui| {
                        let (r, p) = ui.allocate_painter(egui::vec2(8.0, 14.0), Sense::hover());
                        p.circle_filled(r.rect.center(), 3.5, cat_color(c.cat));
                        ui.label(&c.label);
                        if c.inherited {
                            ui.label(RichText::new(tr_format!("from [{}]", c.section.as_deref().unwrap_or(""))).color(theme::FAINT).size(12.0));
                        }
                    });
                }
            })
        } else {
            resp
        };
        if resp.clicked() || resp.drag_started() { self.live.follow = false; }
        if resp.clicked() {
            self.selected = Some(key.to_string());
            self.drawer = Drawer::Key;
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
        let n_changes = self.ed.as_ref().map_or(0, |ed| {
            self.saved_diff.changes(&ed.base, &ed.text).iter().flatten().filter(|line| line.kind != ' ').count()
        });
        egui::TopBottomPanel::bottom("drawer")
            .resizable(self.drawer_open)
            .min_height(if self.drawer_open { 180.0 } else { 0.0 })
            .default_height(230.0)
            .max_height(520.0)
            .frame(egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0_f32, theme::LINE)).inner_margin(egui::Margin { left: 20, right: 20, top: 8, bottom: 12 }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (d, name) in [(Drawer::Key, tr("Key").to_string()), (Drawer::Issues, count_label(tr("Issues"), n_issues)), (Drawer::Changes, count_label(tr("Unsaved changes"), n_changes))] {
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
                        if ui.add(theme::ghost(RichText::new(if self.drawer_open { tr("Hide") } else { tr("Show") }).color(theme::MUTED))).clicked() {
                            self.drawer_open = !self.drawer_open;
                        }
                    });
                });
                if !self.drawer_open {
                    return;
                }
                ui.add_space(6.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.drawer {
                    Drawer::Key => self.key_panel(ui, shared),
                    Drawer::Issues => self.issues_panel(ui),
                    Drawer::Changes => self.changes_panel(ui),
                });
            });
    }

    fn key_panel(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let Some(key) = self.selected.clone() else {
            ui.add_space(8.0);
            ui.label(theme::muted(tr("Click a key on the board to see and change what it does. Drag a key onto another to swap them.")));
            return;
        };
        let state = self.state;
        let Some(ed) = self.ed.as_mut() else { return };
        // Editing always uses the manually selected layout, even when a
        // live overlay was visible just before this key was selected.
        let board = Arc::clone(ed.board(state));
        let empty = model::Slot::default();
        let slot = board.view.keys.get(&key).unwrap_or(&empty);
        let changed = board.changed.contains(&key);
        ui.horizontal(|ui| {
            let name = key_label(&key);
            ui.label(RichText::new(if name.chars().count() == 1 && !name.chars().all(char::is_alphanumeric) { format!("{key} ({name})") } else { name }).size(18.0).strong().color(theme::TEXT));
            ui.label(RichText::new(tr_format!("in {}", tr(state.label))).color(theme::MUTED));
            if changed {
                theme::pill(ui, tr("Changed"), theme::ACCENT);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(changed, egui::Button::new(tr("Reset to default"))).clicked() {
                    let default = Doc::parse(crate::editor::default_ini());
                    ed.edit(shared, |d| ops::reset_key(d, &default, state.id, &key));
                }
                let has = slot.controls.iter().any(|c| !c.blocked);
                if ui.add_enabled(has, egui::Button::new(tr("Unbind key"))).clicked() {
                    ed.edit(shared, |d| ops::clear_key(d, state.id, &key));
                }
                if ui.add_enabled(has, egui::Button::new(tr("Move to another key…"))).clicked() {
                    self.capture = Some(Capture::WholeKey { from: key.clone() });
                    self.capture_mods = egui::Modifiers::NONE;
                }
                if ui.add(theme::primary(tr("Add action…"))).on_hover_text(tr("Give this key another action here")).clicked() {
                    self.picker = Some(Picker { key: key.clone(), query: String::new(), to: AddTo::Section, unnamed: false, focus: true });
                }
            });
        });
        ui.add_space(6.0);
        let rows = model::key_rows(&ed.model, slot);
        if rows.is_empty() {
            ui.label(theme::muted(tr("This key does nothing here. Add an action to give it one.")));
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
                        let t = if open { tr("Hide").to_string() } else { tr_format!("{} action{}", m.len(), if m.len() == 1 { "" } else { "s" }) };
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
                            if ui.add(egui::Button::new(RichText::new(tr("Remove")).size(12.5))).on_hover_text(remove_hint(row)).clicked() {
                                let (r2, k) = (row.clone(), key.clone());
                                ed.edit(shared, |d| ops::remove_row(d, state.id, &k, &r2));
                            }
                            if ui.add(egui::Button::new(RichText::new(tr("Move…")).size(12.5))).on_hover_text(tr("Then press the key or mouse button it should go to")).clicked() {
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
                                    if ui.add(egui::Button::new(RichText::new(tr("Remove")).size(12.0))).on_hover_text(remove_hint(&one)).clicked() {
                                        let k = key.clone();
                                        ed.edit(shared, |d| ops::remove_row(d, state.id, &k, &one));
                                    }
                                    if ui.add(egui::Button::new(RichText::new(tr("Move…")).size(12.0))).on_hover_text(tr("Then press the key or mouse button it should go to")).clicked() {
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
            ui.label(RichText::new(tr("No issues: every key and action is one truekeys understands, nothing clashes, and everything the game needs has a key.")).color(theme::GOOD));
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
                    if ui.add(theme::ghost(RichText::new(tr("Show")).color(theme::ACCENT))).clicked() {
                        if let Some(s) = model::state(sid) {
                            self.state = s;
                            self.live.follow = false;
                        }
                        if let Some(k) = &w.key {
                            self.selected = Some(k.clone());
                            self.drawer = Drawer::Key;
                        }
                    }
                }
            });
        }
    }

    fn changes_panel(&mut self, ui: &mut egui::Ui) {
        let Some(ed) = self.ed.as_mut() else { return };
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.changes_vs_default, false, tr("Unsaved changes"));
            ui.selectable_value(&mut self.changes_vs_default, true, tr("Everything changed from the default"));
        });
        ui.add_space(6.0);
        let hunks = if self.changes_vs_default {
            self.default_diff.changes(crate::editor::default_ini(), &ed.text)
        } else {
            self.saved_diff.changes(&ed.base, &ed.text)
        };
        if hunks.is_empty() {
            ui.label(theme::muted(if self.changes_vs_default { tr("Your file is the default.") } else { tr("Nothing unsaved.") }));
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
    /// answers (Esc cancels).
    fn capture_overlay(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        let Some(cap) = self.capture.clone() else { return };
        let what = match &cap {
            Capture::Row { row, from } => tr_format!("the new key for {} (now {})", row_label(row), key_label(from)),
            Capture::WholeKey { from } => tr_format!("the key that should do what {} does", key_label(from)),
        };
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("capture")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(170));
            let card = Rect::from_center_size(rect.center(), Vec2::new(460.0, 150.0));
            ui.painter().rect(card, CornerRadius::same(14), theme::RAISED, Stroke::new(1.0_f32, theme::ACCENT), egui::StrokeKind::Inside);
            ui.painter().text(card.center() - Vec2::new(0.0, 28.0), egui::Align2::CENTER_CENTER, tr("Press a key or mouse button"), egui::FontId::proportional(20.0), theme::TEXT);
            ui.painter().text(card.center() + Vec2::new(0.0, 6.0), egui::Align2::CENTER_CENTER, &what, egui::FontId::proportional(13.5), theme::MUTED);
            ui.painter().text(card.center() + Vec2::new(0.0, 40.0), egui::Align2::CENTER_CENTER, tr("Esc cancels"), egui::FontId::proportional(12.0), theme::FAINT);
            let _ = resp;
        });
        // What was pressed?
        let (pressed, mods_now) = ctx.input(|i| {
            let mut got: Option<&'static str> = None;
            let mut cancel = false;
            for e in &i.events {
                match e {
                    egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } => cancel = true,
                    egui::Event::Key { key, pressed: true, .. } => got = got.or(keys::key_from_egui(*key)),
                    egui::Event::PointerButton { button, pressed: true, .. } => got = got.or(keys::key_from_pointer(*button)),
                    egui::Event::MouseWheel { delta, .. } if delta.y != 0.0 => got = got.or(Some(if delta.y > 0.0 { "WheelUp" } else { "WheelDown" })),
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
            Capture::WholeKey { from } => ed.edit(shared, |d| ops::swap_keys(d, state, &from, &to).map(|(d, _)| (d, Vec::new()))),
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
                ui.label(RichText::new(tr_format!("Add an action to {}", key_label(&pk.key))).size(18.0).strong());
                ui.label(theme::muted(tr_format!("in {}", tr(state.label))));
            });
            ui.add_space(8.0);
            let edit = ui.add(egui::TextEdit::singleline(&mut pk.query).hint_text(tr("Search: jump, reload, horn, map zoom…")).desired_width(f32::INFINITY).margin(egui::vec2(10.0, 8.0)));
            if pk.focus {
                edit.request_focus();
                pk.focus = false;
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(theme::muted(tr("Add it as")));
                ui.selectable_value(&mut pk.to, AddTo::Section, tr("This state, live")).on_hover_text(tr_format!("Goes in [{}]: works at once, also while the game runs.", self.ed.as_ref().map_or(state.sections[0], |ed| state.edit_section(&ed.model))));
                ui.selectable_value(&mut pk.to, AddTo::Native, tr("Native key")).on_hover_text(tr("The game's own binding: its prompts show this key. Applies when the game starts; each action has one native key."));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut pk.unnamed, RichText::new(tr("Show unnamed and unusable actions")).color(theme::MUTED).size(12.0));
                });
            });
            ui.add_space(6.0);
            let mut contexts: Vec<&str> = state.classes.to_vec();
            contexts.extend(["any", state.id]);
            let hits: Vec<_> = actions::search(&pk.query, &contexts).into_iter().filter(|a| pk.unnamed || (a.named && a.control != actions::GameControl::None)).take(150).collect();
            // truekeys' own keys ([options]) that count in this state and match the search.
            let words: Vec<String> = pk.query.split_whitespace().map(str::to_lowercase).collect();
            let opts: Vec<&(&str, &str, &str)> = model::KEY_OPTIONS
                .iter()
                .filter(|(n, l, a)| model::key_option_in(n, state) && words.iter().all(|w| format!("{n} {l} {a} {} {} truekeys", tr(l), tr(a)).to_lowercase().contains(w.as_str())))
                .collect();
            egui::ScrollArea::vertical().max_height(400.0).auto_shrink([false, false]).show(ui, |ui| {
                if hits.is_empty() && opts.is_empty() {
                    ui.label(theme::muted(tr("No action matches.")));
                }
                for (name, label, about) in opts {
                    let now = self_opts.get(*name).cloned().flatten();
                    let resp = egui::Frame::new().fill(theme::RAISED).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (r, p) = ui.allocate_painter(egui::vec2(4.0, 18.0), Sense::hover());
                            p.rect_filled(r.rect, CornerRadius::same(2), theme::ACCENT);
                            ui.label(RichText::new(tr(label)).color(theme::TEXT).size(14.5));
                            ui.label(RichText::new(tr("truekeys key")).color(theme::FAINT).size(12.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(*name).monospace().size(11.5).color(theme::FAINT));
                            });
                        });
                        let where_now = match &now {
                            Some(k) if crate::editor::keys::key_eq(k, &pk.key) => tr("Already on this key.").to_string(),
                            Some(k) => tr_format!("Moves here from {}: one key at a time.", key_label(k)),
                            None => tr("Off now: this gives it a key.").to_string(),
                        };
                        ui.label(RichText::new(format!("{} {where_now}", tr(about))).color(theme::MUTED).size(12.5));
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
                            ui.label(RichText::new(a.display_label()).color(theme::TEXT).size(14.5));
                            if !a.context.is_empty() && a.context != "any" {
                                ui.label(RichText::new(a.display_context()).color(theme::FAINT).size(12.0));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(&a.name).monospace().size(11.5).color(theme::FAINT));
                            });
                        });
                        if a.control == actions::GameControl::None {
                            ui.label(RichText::new(tr("No control in this game: a key bound to it does nothing.")).color(theme::WARN).size(12.0));
                        }
                        if !a.purpose.is_empty() {
                            ui.label(RichText::new(a.display_purpose()).color(theme::MUTED).size(12.5));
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
            if ui.button(tr("Cancel")).clicked() {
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
    /// and opening / exporting a file. Saved with the Bindings tab's Save.
    pub fn settings_cards(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let Some(ed) = self.ed.as_mut() else { return };
        ui.columns(2, |cols| {
            theme::card().show(&mut cols[0], |ui| {
                ui.set_width(ui.available_width());
                theme::title(ui, tr("Mouse and timing"), Some(tr("From truekeys.ini; Save on the Bindings tab writes them.")));
                for (section, key, label, note, lo, hi, whole) in OPTION_ROWS {
                    let current = if *section == "mouse" { ed.model.mouse_option(key) } else { ed.model.option(key) }.unwrap_or("").to_string();
                    let mut set = None;
                    theme::row(ui, tr(label), Some(tr(note)), |ui| set = number_field(ui, key, &current, *lo, *hi, *whole));
                    if let Some(val) = set {
                        let (s, k) = (*section, *key);
                        ed.edit(shared, |d| ops::set_option(d, s, k, &val));
                    }
                }
                theme::divider(ui);
                let mut log = ed.model.option("log").is_some_and(|v| v.eq_ignore_ascii_case("on"));
                theme::row(ui, tr("Write a log while playing"), Some(tr("For reporting a problem. Off saves frame time and disk space.")), |ui| {
                    if theme::toggle(ui, &mut log).changed() {
                        let val = if log { "on" } else { "off" };
                        ed.edit(shared, |d| ops::set_option(d, "options", "log", val));
                    }
                });
                #[cfg(not(windows))]
                {
                    let key = "pengvin_swap_yz_prompts";
                    let mut swap = ed.model.option(key).is_some_and(|v| v.eq_ignore_ascii_case("on"));
                    theme::row(ui, tr("Swap Y and Z in PengVIn prompts"), Some(tr("For QWERTZ if Y triggers Z. Only labels change.")), |ui| {
                        if theme::toggle(ui, &mut swap).changed() {
                            ed.edit(shared, |d| ops::set_option(d, "options", key, if swap { "on" } else { "off" }));
                        }
                    });
                }
            });
            theme::card().show(&mut cols[1], |ui| {
                ui.set_width(ui.available_width());
                theme::title(ui, tr("Files"), Some(tr("Your bindings as a truekeys.ini file.")));
                theme::row(ui, tr("A truekeys.ini file"), Some(tr("Open one, or save yours elsewhere.")), |ui| {
                    if ui.button(tr("Export…")).clicked() {
                        if let Some(path) = rfd::FileDialog::new().set_file_name("truekeys.ini").save_file() {
                            match std::fs::write(&path, &ed.text) {
                                Ok(()) => shared.toast(tr_format!("Exported to {}.", path.display()), true),
                                Err(e) => shared.toast(tr_format!("Couldn't export: {e}", e = e), false),
                            }
                        }
                    }
                    if ui.button(tr("Open…")).clicked() {
                        if let Some(path) = rfd::FileDialog::new().add_filter("truekeys.ini", &["ini", "txt"]).pick_file() {
                            match crate::app::files::read_checked(&path).ok() {
                                Some(t) => {
                                    ed.set_text(t);
                                    shared.toast(tr("Opened: review it on the Bindings tab, then Save."), true);
                                }
                                None => shared.toast(tr("Couldn't read that file."), false),
                            }
                        }
                    }
                });
            });
        });
    }
}

/// Saves bindings as a file to share (a save dialog for `<name>.ini`).
pub fn export_dialog(shared: &mut Shared, name: &str, text: Option<&str>) {
    let Some(text) = text else { return };
    let file: String = name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    if let Some(path) = rfd::FileDialog::new().add_filter(tr("truekeys preset"), &["ini"]).set_file_name(format!("{}.ini", file.trim())).save_file() {
        match std::fs::write(&path, share::export_text(name, text)) {
            Ok(()) => shared.toast(tr_format!("Saved {}: share it, and anyone can import it.", path.display()), true),
            Err(e) => shared.toast(tr_format!("Couldn't save: {e}", e = e), false),
        }
    }
}

/// A truekeys.ini section in plain words (the state it is, or its name).
fn section_label(section: &str) -> String {
    match section {
        "native" => tr("Native keys").into(),
        "options" => tr("Options").into(),
        "mouse" => tr("Mouse").into(),
        "groups" => tr("Groups").into(),
        "common" => tr("Every state").into(),
        s => STATES.iter().find(|st| st.sections[0] == s).map_or_else(|| format!("[{s}]"), |st| tr(st.label).to_string()),
    }
}

/// ([section], key, label, note, lowest, highest, whole numbers only) for the Mouse and timing card.
#[allow(clippy::type_complexity)]
const OPTION_ROWS: &[(&str, &str, &str, &str, f64, f64, bool)] = &[
    ("mouse", "sensitivity", "Mouse sensitivity", "1 is the default; higher turns faster (0.05 to 10).", 0.05, 10.0, false),
    ("mouse", "scoped_sensitivity", "Scoped sensitivity", "For scopes and binoculars; lower turns slower.", 0.05, 10.0, false),
    ("options", "tap_ms", "Tap time (ms)", "How long a tap action is held.", 10.0, 5000.0, true),
    ("options", "hold_ms", "Hold time (ms)", "Held longer than this counts as a hold.", 10.0, 5000.0, true),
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
        let (up, down) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown)));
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
        r.on_hover_text(tr_format!("{} to {}; Enter to set, arrow up / down to step", format(lo), format(hi)));
    }
    out
}

/// One game action: the catalogue's label and its name; what truekeys knows of it on hover.
fn action_name(ui: &mut egui::Ui, name: &str, size: f32) {
    let info = actions::find(name);
    let label = info.map_or_else(|| crate::editor::labels::prettify(name), |i| i.display_label().to_owned());
    let r = ui.label(RichText::new(label).size(size).color(theme::TEXT));
    ui.label(RichText::new(info.map_or(name, |i| i.name.as_str())).monospace().size(11.0).color(theme::FAINT));
    if info.is_some_and(|i| i.control == actions::GameControl::None) {
        ui.label(RichText::new(tr("no control in this game: does nothing")).size(11.5).color(theme::WARN));
    }
    if let Some(p) = info.map(|i| i.display_purpose()).filter(|p| !p.is_empty()) {
        r.on_hover_text(p);
    }
}

/// A row's name in plain words.
fn row_label(row: &model::Row) -> String {
    match &row.kind {
        model::RowKind::Action(a) => crate::editor::labels::prettify(a),
        model::RowKind::Group { label, .. } => label.clone(),
        model::RowKind::Also(_) => tr("More game actions on this key").into(),
        model::RowKind::Note(n) => n.clone(),
        model::RowKind::Blocked => tr("Nothing").into(),
    }
}

fn row_title(ui: &mut egui::Ui, row: &model::Row) {
    match &row.kind {
        model::RowKind::Action(a) => action_name(ui, a, 14.5),
        model::RowKind::Group { word, .. } => {
            ui.label(RichText::new(row_label(row)).size(14.5).color(theme::TEXT));
            ui.label(RichText::new(word).monospace().size(11.0).color(theme::FAINT)).on_hover_text(tr("A truekeys group: one key for several game actions that mean the same direction"));
        }
        model::RowKind::Also(_) => {
            ui.label(RichText::new(tr("More game actions on this key")).size(14.5).color(theme::TEXT))
                .on_hover_text(tr("The game had these on the same controller button as this key's main action, for other prompts and minigames. truekeys keeps them here so those prompts work from the keyboard. Open the list to move or remove any of them."));
        }
        model::RowKind::Note(n) => {
            let r = ui.label(RichText::new(n).size(14.5).color(theme::TEXT));
            if let model::RowSrc::Option { name } = &row.src {
                ui.label(RichText::new(name).monospace().size(11.0).color(theme::FAINT));
                if let Some((_, _, about)) = model::KEY_OPTIONS.iter().find(|(n, _, _)| n == name) {
                    r.on_hover_text(tr(about));
                }
            }
        }
        model::RowKind::Blocked => {
            ui.label(RichText::new(tr("Nothing here")).size(14.5).color(theme::MUTED)).on_hover_text(tr("This state's line is empty on purpose, so the parent sections don't answer for this key."));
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
        model::RowSrc::Native => t.push(tr("native key").into()),
        model::RowSrc::Hidden { key } => t.push(tr_format!("via hidden key {key}", key = key)),
        model::RowSrc::Line { section, inherited: true, .. } => t.push(tr_format!("from [{section}]", section = section)),
        model::RowSrc::Line { .. } => {}
        model::RowSrc::Option { .. } => t.push(tr("truekeys key").into()),
    }
    t
}

fn remove_hint(row: &model::Row) -> String {
    match &row.src {
        model::RowSrc::Native => tr("Takes it off this key's [native] line (the game reads that at start)").into(),
        model::RowSrc::Hidden { key } => tr_format!("Takes it off the hidden key {key}: every key that presses {key} loses it", key = key),
        model::RowSrc::Line { section, inherited: true, .. } => tr_format!("Takes it off this key in this state only; [{section}] stays as it is", section = section),
        model::RowSrc::Line { .. } => tr("Takes it off this key in this state").into(),
        model::RowSrc::Option { name } => tr_format!("Turns the {} off: it has no key until you give it one (Add action on any key)", ops::option_label(name).to_lowercase()),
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

/// A label short enough for a keycap: the first of "a / b / c", without "(…)", "Weapon slot 3"
/// as "Slot 3", "Acts as C (…)" as "As C", and without the leading context word of the game's name
/// ("Vehicle horn" as "Horn": the state says it). The drawer and the hover show the whole label.
fn cap_label(label: &str) -> String {
    let mut s = label.to_string();
    for p in ["Vehicle ", "Game menu ", "Menu ", "Minigame ", "Wheel "] {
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
    // Shorten the key faces only. Search, tooltips and the drawer keep the complete label.
    if crate::i18n::current() == crate::i18n::Language::BrazilianPortuguese {
        match s.as_str() {
            "Câmera cinematográfica" => return "Modo cinema".into(),
            "Resposta positiva ao alvo" => return "Resp. positiva".into(),
            "Resposta negativa ao alvo" => return "Resp. negativa".into(),
            "Selecionar modo do radar" => return "Modo do radar".into(),
            _ => {}
        }
    }
    if let Some(rest) = s.strip_prefix("Weapon slot ") {
        return format!("Slot {rest}");
    }
    if let Some(rest) = s.strip_prefix("Acts as ") {
        return format!("As {rest}");
    }
    s
}

/// Like [`one_line`], but a word wider than `width` makes the text smaller
/// instead of breaking the word (down to 7 px).
fn fitted(ui: &egui::Ui, text: String, size: f32, color: Color32, width: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    // Each size measured (glyphs snap to pixels, so widths don't scale evenly at small sizes).
    let widest = |sz: f32| text.split_whitespace().map(|w| ui.fonts(|f| f.layout_no_wrap(w.to_string(), egui::FontId::proportional(sz), color).size().x)).fold(0.0_f32, f32::max);
    // A Chinese phrase has no space between words. Let the text lay out by character
    // rather than shrinking the whole phrase to the size of one key.
    if text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
        return one_line(ui, text, size, color, width, rows);
    }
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


#[cfg(test)]
mod live_cache_tests {
    use super::*;
    use std::fs;

    #[test]
    fn waiting_notice_follows_an_implicit_native_change() {
        let mut cache = WaitingCache::default();
        let old = "[native]\nJ = JUMP\n[foot]\nB = COVER\n";
        let other = old.replace("B = COVER", "X = COVER");
        let moved = old.replace("B = COVER", "X = key:F24");
        assert_eq!(cache.count(old, other.as_str()), Some(0));
        assert_eq!(cache.count(old, &moved), None);
        assert_eq!(cache.count(&moved, &moved), Some(0));
        assert_eq!(cache.count(&moved, old), None);
    }

    #[test]
    fn waiting_notice_tracks_either_side_of_a_move() {
        let mut cache = WaitingCache::default();
        let start = "[native]\nF21 = PICKUP\n[foot]\nE = key:F21\n";
        let other = "[native]\n[foot]\nE = key:F21\n";
        let moved = "[native]\n[foot]\nK = PICKUP\n";
        assert_eq!(cache.count(start, other), Some(1));
        assert_eq!(cache.count(start, moved), None);
        assert_eq!(cache.count(start, moved), None);
        assert_eq!(cache.count(other, moved), Some(0));
        assert_eq!(cache.count(moved, start), None);
    }

    #[test]
    fn changes_follow_edits_undo_redo_and_new_baselines() {
        let first = "[foot]\nQ = COVER\n";
        let second = "[foot]\nE = COVER\n";
        let external = "[foot]\nF = COVER\n";
        let mut ed = Editor::new(first.into(), None);
        let mut cache = DiffCache::default();
        assert!(cache.changes(&ed.base, &ed.text).is_empty());
        ed.set_text(second.into());
        let ptr = cache.changes(&ed.base, &ed.text).as_ptr();
        assert_eq!(cache.changes(first, second), doc::diff_hunks(first, second, 1));
        assert_eq!(cache.changes(&ed.base, &ed.text).as_ptr(), ptr);
        ed.undo();
        assert!(cache.changes(&ed.base, &ed.text).is_empty());
        ed.redo();
        ed.base = external.into();
        assert_eq!(cache.changes(&ed.base, &ed.text), doc::diff_hunks(external, second, 1));
        ed.base.clone_from(&ed.text);
        assert!(cache.changes(&ed.base, &ed.text).is_empty());
    }

    #[test]
    fn cached_codes_match_the_keyboard_and_mouse() {
        let check = |key: &str| assert_eq!(LIVE_CODES.get(key).copied(), super::super::live::code(key), "{key}");
        for block in layout::BLOCKS {
            for row in block {
                if let layout::Row::Keys(caps) = row {
                    for cap in *caps {
                        check(cap.key);
                    }
                }
            }
        }
        for &(key, _) in layout::MOUSE {
            check(key);
        }
    }

    #[test]
    fn live_repaints_never_delay_a_save_result_or_folder_switch() {
        let dir = std::env::temp_dir().join(format!("truekeys-board-files-{}", std::process::id()));
        let other = dir.join("other");
        fs::create_dir_all(&other).unwrap();
        let ini = dir.join(crate::core::INI);
        fs::write(&ini, "first").unwrap();
        fs::write(other.join(crate::core::INI), "second").unwrap();
        let mut shared = super::super::test_shared(&egui::Context::default(), &dir);
        shared.settings.game_folder = dir.display().to_string();
        let mut tab = BindingsTab::new();
        tab.sync(&mut shared);
        let later = Instant::now() + Duration::from_secs(60);
        tab.next_file_check = later;
        fs::write(&ini, "saved").unwrap();
        tab.sync(&mut shared);
        assert_eq!(tab.ed.as_ref().unwrap().base, "first");
        shared.ini_generation += 1;
        tab.sync(&mut shared);
        assert_eq!(tab.ed.as_ref().unwrap().base, "saved");
        tab.next_file_check = later;
        shared.settings.game_folder = other.display().to_string();
        tab.sync(&mut shared);
        assert_eq!(tab.ed.as_ref().unwrap().base, "second");
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod language_tests {
    use super::*;
    use crate::i18n::{self, Language};
    #[test]
    fn cached_radio_views_distinguish_live_bases_and_manual_selection() {
        let mut ed = Editor::new(crate::editor::default_ini().to_owned(), None);
        let radio = model::state("radio").unwrap();
        let boat = Arc::clone(ed.board_for(radio, Some("boat")));
        let foot = Arc::clone(ed.board_for(radio, Some("foot")));
        assert_ne!(boat.view.order, foot.view.order);
        assert!(boat.changed.is_empty() && foot.changed.is_empty());
        assert!(!Arc::ptr_eq(&foot, ed.board(radio)));
        assert!(Arc::ptr_eq(&boat, ed.board_for(radio, Some("boat"))));
    }

    #[test]
    fn board_cache_tracks_added_and_removed_keys_through_undo() {
        let text = crate::editor::default_ini().to_owned();
        let mut ed = Editor::new(text.clone(), None);
        let state = model::state("foot").unwrap();
        let original = Arc::clone(ed.board(state));
        assert!(original.changed.is_empty());
        assert!(Arc::ptr_eq(&original, ed.board(state)));
        ed.set_text(text.replacen("M = MAP", "K = MAP", 1));
        let changed = Arc::clone(ed.board(state));
        assert!(!Arc::ptr_eq(&original, &changed));
        assert!(changed.changed.contains("K") && changed.changed.contains("M"));
        ed.undo();
        assert!(ed.board(state).changed.is_empty());
        ed.redo();
        assert_eq!(ed.board(state).changed, changed.changed);
    }

    #[test]
    fn keyboard_and_picker_agree_on_canonical_attack_names_in_all_languages() {
        let id = actions::find("ATTACK").unwrap().index;
        for lang in [Language::English, Language::SimplifiedChinese, Language::BrazilianPortuguese, Language::English] {
            i18n::set(lang);
            let mut ed = Editor::new(crate::editor::default_ini().to_owned(), None);
            let board = Arc::clone(ed.board(model::state("foot").unwrap()));
            let search = |query: &str| KeySearch::new(query, &board, &ed.model);
            assert!(search(" ").matches("F12"));
            assert!(board.terms.get().is_none());
            for query in [" INPUT_ATTACK ", "input_attack", &format!("ID_{id:X}")] {
                let find = search(query);
                assert!(find.matches("Mouse1"), "{query}");
                assert!(!find.matches("W"));
            }
            assert!(search("mous").matches("Mouse1"));
            assert!(search(" ").matches("W"));
            assert!(!search("INPUT_UNKNOWN_F00").matches("Mouse1"));
            if lang == Language::BrazilianPortuguese {
                for query in ["câmera", "CÂMERA", "INPUT_CINEMATIC_CAM"] {
                    assert!(search(query).matches("Esc"), "{query}");
                }
            }
            if lang == Language::SimplifiedChinese {
                assert!(search("攻击").matches("Mouse1"));
            }
        }
    }

    fn highlights(ed: &mut Editor, state: &str, key: &str, query: &str) -> bool {
        let board = Arc::clone(ed.board(model::state(state).unwrap()));
        KeySearch::new(query, &board, &ed.model).matches(key)
    }

    #[test]
    fn keyboard_search_finds_actions_in_hidden_slots_groups_and_secondary_rows() {
        let mut ed = Editor::new(crate::editor::default_ini().to_owned(), None);
        for (lang, key, query) in [
            (Language::English, "E", "INPUT_CONTEXT"),
            (Language::English, "E", "id_065"),
            (Language::English, "E", "INPUT_SCRIPT_RUP"),
            (Language::English, "A", "INPUT_VEH_CAR_TURN_LEFT_ONLY"),
            (Language::English, "R", "Vehicle reload"),
            (Language::SimplifiedChinese, "E", "情境互动"),
            (Language::SimplifiedChinese, "R", "载具装填弹药"),
            (Language::SimplifiedChinese, "A", "汽车左转"),
            (Language::SimplifiedChinese, "Num8", "载具上下移动"),
            (Language::BrazilianPortuguese, "E", "INTERAGIR"),
        ] {
            if i18n::current() != lang {
                i18n::set(lang);
                ed.rebuild();
            }
            assert!(highlights(&mut ed, "car", key, query), "{key}: {query}");
            assert!(!highlights(&mut ed, "car", "D", query), "{query}");
        }
        i18n::set(Language::English);
    }

    #[test]
    fn keyboard_search_tracks_overrides_moves_and_undo() {
        let text = "[native]\nF22 = ID_065\n[vehicle]\nE = key:F22\n[car : vehicle]\nE =\n[motorbike : vehicle]\n";
        let mut ed = Editor::new(text.into(), None);
        let found = |ed: &mut Editor, state, key| highlights(ed, state, key, "INPUT_CONTEXT");
        assert!(!found(&mut ed, "car", "E"));
        assert!(found(&mut ed, "motorbike", "E"));
        ed.set_text(text.replace("E = key:F22", "K = key:F22"));
        assert!(!found(&mut ed, "motorbike", "E"));
        assert!(found(&mut ed, "motorbike", "K"));
        ed.undo();
        assert!(found(&mut ed, "motorbike", "E"));
        assert!(!found(&mut ed, "motorbike", "K"));
        ed.redo();
        assert!(found(&mut ed, "motorbike", "K"));
    }

    #[test]
    fn switching_display_preserves_unsaved_input_history_and_bindings_in_every_state() {
        let mut tab = BindingsTab::new();
        let original = crate::editor::default_ini().to_string();
        let changed = format!("{original}\n# user edit: Settings / 跳跃\n");
        let mut edit = Editor::new(original.clone(), None);
        edit.set_text(changed.clone());
        tab.ed = Some(edit);
        let mut previous = None;
        for lang in [Language::English, Language::SimplifiedChinese, Language::BrazilianPortuguese, Language::English] {
            i18n::set(lang);
            tab.refresh_display();
            let e = tab.ed.as_mut().unwrap();
            assert!(e.dirty());
            assert_eq!((e.text.as_str(), e.base.as_str(), e.undo.as_slice()), (changed.as_str(), original.as_str(), std::slice::from_ref(&original)));
            assert_eq!(e.doc.text(), changed);
            let by_state: Vec<_> = STATES.iter().flat_map(|st| e.board(st).view.keys.iter()
                .map(|(key, slot)| (st.id, key.clone(), model::slot_sig(Some(slot)))).collect::<Vec<_>>()).collect();
            if let Some(last) = &previous { assert_eq!(last, &by_state); }
            previous = Some(by_state);
        }
        let e = tab.ed.as_mut().unwrap();
        e.undo();
        assert_eq!(e.text, original);
        e.redo();
        assert_eq!(e.text, changed);
    }
}

#[test]
fn compact_portuguese_caps_keep_full_labels_for_search() {
    use crate::i18n::{self, Language};
    let before = i18n::current();
    i18n::set(Language::BrazilianPortuguese);
    let camera = tr("Cinematic camera");
    assert_eq!(cap_label(camera), "Modo cinema");
    assert_eq!(camera, "Câmera cinematográfica");
    assert_eq!(cap_label(tr("Interact lock-on positive")), "Resp. positiva");
    assert_eq!(cap_label(tr("Interact lock-on negative (alt)")), "Resp. negativa");
    i18n::set(before);
}

#[cfg(test)]
mod save_sync {
    use super::*;
    use crate::app::{data, game, profiles::Profiles};
    use std::{fs, path::PathBuf, time::Duration};

    const OLD: &str = "[native]\nSpace = JUMP\n[foot]\nW = MOVE_UD*-1\n";
    const NEW: &str = "[native]\nLShift = JUMP\n[foot]\nS = MOVE_UD\n";
    const LIVE: &str = "[native]\nSpace = JUMP\n[foot]\nS = MOVE_UD\n";

    fn fixture(name: &str) -> (PathBuf, Shared, BindingsTab) {
        let d = std::env::temp_dir().join(format!("truekeys-sync-{name}-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("truekeys.ini"), OLD).unwrap();
        let settings = data::Settings { game_folder: d.display().to_string(), ..Default::default() };
        let mut s = Shared { data_dir: d.clone(), settings, profiles: Profiles::load(&d), running: false,
            last_poll: None, toasts: vec![], hotkeys: None, job: None, last_outcome: None, ini_generation: 0,
            was_running: None, ctx: egui::Context::default(), show_install: false };
        let mut b = BindingsTab::new();
        b.sync(&mut s);
        b.ed.as_mut().unwrap().stamp = None; // Observe the replacement even on a coarse clock.
        b.open_text(NEW.into());
        (d, s, b)
    }

    fn wait(mut done: impl FnMut() -> bool) {
        let start = std::time::Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn finish(s: &mut Shared, b: &mut BindingsTab) {
        wait(|| { s.finish_job(); !s.busy() });
        b.sync(s);
    }

    #[test]
    fn a_game_exit_can_start_a_second_write_before_the_editor_refreshes() {
        for case in ["flush", "blocked", "external", "reverted"] {
            let (d, mut s, mut b) = fixture(case);
            s.running = true;
            b.save(&mut s);
            let path = d.join("truekeys.ini");
            wait(|| fs::read_to_string(&path).ok().as_deref() == Some(LIVE));
            let draft = if case == "reverted" { LIVE } else { "# next draft" };
            b.open_text(draft.into());
            fs::write(d.join(game::STATUS_FILE), "loads 1\nproblems 0\n").unwrap();
            wait(|| { s.finish_job(); !s.busy() });
            assert_eq!(s.pending().as_deref(), Some(NEW));
            // tick can launch flush_pending immediately after finish_job, before the Bindings view runs.
            fs::remove_file(d.join(game::STATUS_FILE)).unwrap();
            s.running = false;
            if case == "blocked" {
                fs::rename(s.backups_dir(), d.join("existing")).unwrap();
                fs::write(s.backups_dir(), "blocked").unwrap();
            }
            s.flush_pending();
            if case != "blocked" {
                wait(|| fs::read_to_string(&path).ok().as_deref() == Some(NEW));
            }
            b.sync(&mut s);
            let early = b.outside_change;
            if case == "external" {
                fs::write(&path, "# other writer").unwrap();
            }
            finish(&mut s, &mut b);
            assert_eq!(b.ed.as_ref().unwrap().text, draft);
            assert_eq!(b.ed.as_ref().unwrap().base, fs::read_to_string(&path).unwrap());
            assert!(b.dirty());
            assert_eq!(s.pending().is_some(), case == "blocked");
            assert!(!early, "{case}");
            assert_eq!(b.outside_change, case == "external", "{case}");
            fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn an_editor_opened_before_another_window_saved_keeps_both_drafts() {
        let (d, mut s, mut b) = fixture("stale-window");
        let (other, mut writer, _) = fixture("second-window");
        fs::write(d.join(game::STATUS_FILE), "loads 0\n").unwrap();
        s.tick(&s.ctx.clone());
        writer.data_dir = s.data_dir.clone();
        writer.settings.game_folder = s.settings.game_folder.clone();
        writer.tick(&writer.ctx.clone());
        let queued = OLD.replace("Space", "LShift");
        writer.apply(queued.clone(), "Bindings", None);
        wait(|| { writer.finish_job(); !writer.busy() });
        assert_eq!(s.pending(), Some(queued.clone()));
        // This tab never loaded the other editor's queued native edit.
        b.open_text(LIVE.into());
        b.save(&mut s);
        assert!(!s.busy() && b.dirty());
        assert_eq!(b.ed.as_ref().unwrap().text, LIVE);
        assert_eq!(s.pending(), Some(queued));
        assert_eq!(fs::read_to_string(d.join("truekeys.ini")).unwrap(), OLD);
        fs::remove_dir_all(d).unwrap();
        fs::remove_dir_all(other).unwrap();
    }

    #[test]
    fn movement_edits_keep_the_active_presets_waiting_native_key() {
        let (d, mut s, mut b) = fixture("active-preset");
        b.open_text(OLD.into());
        let status = d.join(game::STATUS_FILE);
        fs::write(&status, "loads 0\n").unwrap();
        let ctx = s.ctx.clone();
        s.tick(&ctx);
        let jump = OLD.replace("Space", "LShift");
        let id = s.profiles.create("Jump", &jump).unwrap().id;
        s.apply_profile(&id);
        wait(|| { s.tick(&ctx); !s.busy() });
        b.sync(&mut s);
        assert!(!b.dirty() && !b.outside_change);
        let visible = b.ed.as_ref().unwrap().text.clone();
        b.open_text(visible.replace("W = MOVE_UD*-1", "S = MOVE_UD"));
        b.save(&mut s);
        let ini = d.join("truekeys.ini");
        wait(|| fs::read_to_string(&ini).ok().as_deref() == Some(LIVE));
        fs::write(&status, "loads 1\n").unwrap();
        wait(|| { s.tick(&ctx); !s.busy() });
        b.sync(&mut s);
        assert_eq!((s.pending(), s.profiles.text(&id)), (Some(NEW.into()), Some(NEW.into())));
        assert!(!b.dirty() && !b.outside_change);
        // Explicitly restoring the live key cancels the pending edit with no live write.
        b.open_text(LIVE.into());
        assert!(b.dirty());
        b.ed.as_mut().unwrap().undo();
        assert!(!b.dirty());
        b.ed.as_mut().unwrap().redo();
        b.save(&mut s);
        wait(|| { s.tick(&ctx); !s.busy() });
        b.sync(&mut s);
        assert!(s.pending().is_none() && !b.dirty() && !b.outside_change);
        assert_eq!(s.profiles.text(&id).as_deref(), Some(LIVE));
        assert_eq!(fs::read_to_string(ini).unwrap(), LIVE);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_switch_during_editing_does_not_authorize_overwriting_an_unseen_preset() {
        let (d, mut s, mut b) = fixture("switch-hotkey");
        let jump = OLD.replace("Space", "H");
        let id = s.profiles.create("Jump", &jump).unwrap().id;
        fs::write(d.join(game::STATUS_FILE), "loads 0\n").unwrap();
        s.tick(&s.ctx.clone());
        s.apply_profile(&id); // e.g. the profile hotkey, with a draft already in the editor
        finish(&mut s, &mut b);
        assert!(b.dirty() && !b.outside_change);
        assert_eq!(b.ed.as_ref().unwrap().text, NEW);
        b.save(&mut s);
        assert!(!s.busy());
        assert_eq!(s.pending().as_ref(), Some(&jump));
        assert_eq!(s.profiles.text(&id), Some(jump));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_failed_live_save_cannot_replace_the_active_profile() {
        for mode in ["backup", "rollback", "queue-race", "other-editor"] {
            let (d, mut s, mut b) = fixture(&format!("profile-{mode}"));
            let status = d.join(game::STATUS_FILE);
            fs::write(&status, "loads 0\n").unwrap();
            let ctx = s.ctx.clone();
            s.tick(&ctx);
            let id = s.profiles.create("Mine", OLD).unwrap().id;
            s.settings.active_profile = id.clone();
            if mode == "backup" {
                fs::write(s.backups_dir(), "not a directory").unwrap();
            }
            b.save(&mut s);
            let other = OLD.replace("Space", "H");
            if mode != "backup" {
                wait(|| fs::read_to_string(d.join("truekeys.ini")).ok().as_deref() == Some(LIVE));
                if mode == "queue-race" {
                    fs::write(d.join("pending.ini"), "another draft").unwrap();
                }
                if mode == "other-editor" {
                    fs::write(d.join("profiles").join(format!("{id}.ini")), &other).unwrap();
                }
                let problems = usize::from(mode == "rollback");
                fs::write(&status, format!("loads 1\nproblems {problems}\n")).unwrap();
            }
            wait(|| { s.tick(&ctx); !s.busy() });
            b.sync(&mut s);
            let out = s.last_outcome.as_ref().unwrap();
            assert!(out.error.is_some() || out.rolled_back || mode == "other-editor", "{mode}");
            assert_eq!(s.profiles.text(&id).as_deref(), Some(if mode == "other-editor" { &other[..] } else { OLD }), "{mode}");
            assert_eq!(b.ed.as_ref().unwrap().text, NEW);
            if mode == "queue-race" {
                assert_eq!(fs::read_to_string(d.join("pending.ini")).unwrap(), "another draft");
            }
            if mode == "other-editor" {
                assert!(out.preset_warning.is_some());
                assert_eq!(s.pending().as_deref(), Some(NEW));
            }
            assert!(!b.saved_for_close(&s));
            fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn a_newer_file_before_the_next_poll_still_needs_a_choice() {
        let (d, mut s, mut b) = fixture("before-poll");
        let path = d.join("truekeys.ini");
        let latest = OLD.replace("Space", "H");
        fs::write(&path, &latest).unwrap();
        b.save(&mut s);
        b.save(&mut s);
        assert!(b.dirty() && b.outside_change && !s.busy());
        assert_eq!(fs::read_to_string(&path).unwrap(), latest);
        b.outside_change = false; // Keep mine
        b.save(&mut s);
        finish(&mut s, &mut b);
        assert_eq!(fs::read_to_string(path).unwrap(), NEW);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn tracking_requires_the_previous_profile_with_the_installed_host() {
        for host in [false, true] {
            let (d, mut s, _) = fixture(if host { "installed-host" } else { "old-profile" });
            let path = d.join("truekeys.ini");
            let preset = if host { OLD.to_owned() } else { OLD.replace("Space", "H") };
            let id = s.profiles.create("Personal", &preset).unwrap().id;
            s.settings.active_profile = id.clone();
            s.save_settings();
            let original = if host { crate::vodka::set_ini(OLD, true) } else { OLD.into() };
            let next = if host { crate::vodka::set_ini(NEW, true) } else { NEW.into() };
            fs::write(&path, &original).unwrap();
            let mut b = BindingsTab::new();
            b.sync(&mut s);
            b.open_text(next.clone());
            b.save(&mut s);
            if !host {
                assert!(!s.busy() && b.dirty() && s.settings.active_profile.is_empty());
                assert_eq!(fs::read_to_string(&path).unwrap(), original);
                assert!(data::Settings::load(&d).active_profile.is_empty());
                b.save(&mut s); // after review, save only to the game
            }
            finish(&mut s, &mut b);
            assert_eq!(fs::read_to_string(path).unwrap(), next);
            assert_eq!(s.profiles.text(&id), Some(if host { next } else { preset }));
            fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn reopening_a_live_game_keeps_its_saved_native_edit_on_the_next_save() {
        let (d, mut s, mut b) = fixture("reopen");
        let queued = OLD.replace("Space", "LShift");
        let status = d.join(game::STATUS_FILE);
        fs::write(&status, "loads 0\n").unwrap();
        s.running = true;
        b.open_text(queued.clone());
        b.save(&mut s);
        finish(&mut s, &mut b);
        s.tick(&s.ctx.clone());
        let mut b = BindingsTab::new();
        b.sync(&mut s);
        let ed = b.ed.as_ref().unwrap();
        assert_eq!((&*ed.text, &*ed.base), (&*queued, OLD));
        assert!(!b.dirty() && !b.outside_change);
        b.open_text(ed.text.replace("W = MOVE_UD*-1", "S = MOVE_UD"));
        b.save(&mut s);
        wait(|| fs::read_to_string(d.join("truekeys.ini")).ok().as_deref() == Some(LIVE));
        fs::write(&status, "loads 1\n").unwrap();
        finish(&mut s, &mut b);
        assert_eq!(s.pending().as_deref(), Some(NEW));
        assert!(!b.outside_change);
        assert_eq!(b.ed.as_ref().unwrap().text, NEW);
        let next = NEW.replace("LShift", "H");
        b.open_text(next.clone());
        b.save(&mut s);
        finish(&mut s, &mut b);
        assert_eq!(s.pending(), Some(next));
        assert!(!b.outside_change);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn save_before_the_next_tick_is_not_an_external_edit() {
        let (d, mut s, mut b) = fixture("save");
        b.save(&mut s);
        wait(|| fs::read_to_string(d.join("truekeys.ini")).ok().as_deref() == Some(NEW));
        b.sync(&mut s); // The worker has written but tick hasn't collected the result.
        let warned = b.outside_change;
        finish(&mut s, &mut b);
        assert!(!warned && !b.outside_change && !b.dirty());
        b.ed.as_mut().unwrap().undo();
        assert_eq!(b.ed.as_ref().unwrap().text, OLD);
        assert!(b.dirty());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn external_edit_between_write_and_completion_preserves_the_draft_and_warns() {
        let (d, mut s, mut b) = fixture("conflict");
        let path = d.join("truekeys.ini");
        b.save(&mut s);
        wait(|| fs::read_to_string(&path).ok().as_deref() == Some(NEW));
        b.open_text("# newer draft".into());
        fs::write(&path, "# external").unwrap();
        finish(&mut s, &mut b);
        assert!(b.outside_change && b.dirty());
        let ed = b.ed.as_ref().unwrap();
        assert_eq!((&*ed.text, &*ed.base), ("# newer draft", "# external"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn live_save_and_flush_keep_new_edits_without_a_false_conflict() {
        let (d, mut s, mut b) = fixture("staged");
        s.running = true;
        b.save(&mut s);
        let path = d.join("truekeys.ini");
        wait(|| fs::read_to_string(&path).ok().as_deref() == Some(LIVE));
        b.sync(&mut s);
        fs::write(d.join(game::STATUS_FILE), "loads 1\nproblems 0\n").unwrap();
        finish(&mut s, &mut b);
        assert_eq!(s.pending().as_deref(), Some(NEW));
        assert_eq!(b.ed.as_ref().unwrap().base, LIVE);
        assert!(!b.outside_change);
        fs::remove_file(d.join(game::STATUS_FILE)).unwrap();
        s.running = false;
        s.flush_pending();
        b.open_text("# later draft".into());
        wait(|| fs::read_to_string(&path).ok().as_deref() == Some(NEW));
        b.sync(&mut s);
        finish(&mut s, &mut b);
        assert!(s.pending().is_none() && !b.outside_change && b.dirty());
        let ed = b.ed.as_ref().unwrap();
        assert_eq!((&*ed.text, &*ed.base), ("# later draft", NEW));
        fs::remove_dir_all(d).unwrap();
    }

    fn saving(s: Shared, b: BindingsTab) -> crate::ui::App {
        use crate::ui::{install, settings, App, CloseState, Tab};
        App { tab: Tab::Bindings, shared: s, bindings: b, install: install::InstallTab::new(),
            settings: settings::SettingsTab::default(), close: CloseState::Saving, #[cfg(debug_assertions)] snapshot: None }
    }

    fn wants_close(s: Shared, b: BindingsTab) -> bool {
        let mut app = saving(s, b);
        let out = egui::Context::default().run(Default::default(), |ctx| app.close_guard(ctx));
        out.viewport_output.values().flat_map(|v| &v.commands).any(|cmd| matches!(cmd, egui::ViewportCommand::Close))
    }

    #[test]
    fn another_close_request_must_wait_for_save_and_close() {
        let (d, mut s, mut b) = fixture("close-again");
        b.save(&mut s);
        b.ed.as_mut().unwrap().undo();
        let mut app = saving(s, b);
        let mut input = egui::RawInput::default();
        input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
        let out = egui::Context::default().run(input, |ctx| app.close_guard(ctx));
        assert!(out.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::CancelClose));
        finish(&mut app.shared, &mut app.bindings);
        assert!(app.bindings.dirty());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_failed_save_keeps_the_draft_and_the_window() {
        let (d, mut s, mut b) = fixture("failure");
        fs::write(s.backups_dir(), "blocked").unwrap();
        b.save(&mut s);
        finish(&mut s, &mut b);
        assert!(s.last_outcome.as_ref().unwrap().error.is_some());
        assert!(b.dirty() && !b.outside_change);
        assert_eq!(fs::read_to_string(d.join("truekeys.ini")).unwrap(), OLD);
        assert!(!wants_close(s, b));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn unreadable_original_keeps_the_draft_for_retry() {
        let (d, mut s, mut b) = fixture("retry");
        let path = d.join("truekeys.ini");
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        b.save(&mut s);
        finish(&mut s, &mut b);
        assert!(s.last_outcome.as_ref().unwrap().error.is_some());
        assert!(b.dirty());
        fs::remove_dir(&path).unwrap();
        fs::write(&path, OLD).unwrap();
        b.save(&mut s);
        finish(&mut s, &mut b);
        assert_eq!(fs::read_to_string(&path).unwrap(), NEW);
        assert!(wants_close(s, b));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn save_and_close_does_not_discard_an_undo_during_the_save() {
        let (d, mut s, mut b) = fixture("undo");
        b.save(&mut s);
        b.ed.as_mut().unwrap().undo();
        finish(&mut s, &mut b);
        assert_eq!(fs::read_to_string(d.join("truekeys.ini")).unwrap(), NEW);
        assert_eq!(b.ed.as_ref().unwrap().text, OLD);
        assert!(b.dirty() && !b.outside_change);
        assert!(!wants_close(s, b));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn save_and_close_checks_the_persisted_queue_and_external_conflicts() {
        for mode in ["saved", "rejected", "lost", "outside", "edited"] {
            let (d, mut s, mut b) = fixture(mode);
            s.running = true;
            b.save(&mut s);
            let path = d.join("truekeys.ini");
            wait(|| fs::read_to_string(&path).ok().as_deref() == Some(LIVE));
            b.sync(&mut s);
            if mode == "outside" { fs::write(&path, "# outside").unwrap(); }
            if mode == "edited" { b.open_text("# newer draft".into()); }
            let status = if mode == "rejected" { "loads 1\nproblems 1\n" } else { "loads 1\nproblems 0\n" };
            fs::write(d.join(game::STATUS_FILE), status).unwrap();
            finish(&mut s, &mut b);
            if mode == "lost" { fs::remove_file(d.join("pending.ini")).unwrap(); }
            if mode == "rejected" {
                assert!(s.last_outcome.as_ref().unwrap().rolled_back);
                assert_eq!(fs::read_to_string(&path).unwrap(), OLD);
                assert!(s.pending().is_none());
            }
            assert_eq!(b.outside_change, mode == "outside");
            assert_eq!(wants_close(s, b), mode == "saved", "{mode}");
            fs::remove_dir_all(d).unwrap();
        }
    }
}
