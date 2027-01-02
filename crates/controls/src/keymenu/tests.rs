use super::*;
use std::collections::BTreeSet;

const AZERTY: [u8; 26] = *b"QBCDEFGHIJKLMNOPARSTUVZXYW";
const US: [u8; 26] = *b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";

#[test]
fn incomplete_hooks_leave_the_page_or_just_the_pause_row_disabled() {
    for (page_ok, row_ok) in [(false, false), (true, false), (true, true)] {
        let state = Registration::new();
        let check = |ok| {
            assert!(!state.page() && !state.row(), "a callback before the last write must pass through");
            if ok { Ok(()) } else { Err("failed write".to_string()) }
        };
        let result = state.install(|| check(page_ok), || {
            assert!(page_ok, "do not attempt the row without the page");
            check(row_ok)
        });
        assert_eq!(result.is_ok(), page_ok);
        assert_eq!(result.is_ok_and(|fallback| fallback.is_some()), page_ok && !row_ok);
        assert_eq!((state.page(), state.row()), (page_ok, page_ok && row_ok));
    }
}

/// The step, the file and the game's alerts, without the game.
struct Pc {
    ui: Ui,
    d: Driver,
    file: String,
    now: u64,
    letters: [u8; 26],
    down: Vec<u16>,
    wheel: i32,
    accept: bool,
    focus: Option<Item>,
    /// The alert on screen, and every one there was.
    alert: Option<Ask>,
    seen: Vec<Ask>,
    /// The screen is up.
    open: bool,
    writable: bool,
    writes: usize,
    no_alerts: bool,
    /// The game's listener byte is where this build has it.
    listeners: bool,
    /// An alert of the game's own is up.
    other: bool,
}
struct Screen<'a>(&'a mut Option<Ask>, &'a mut Vec<Ask>, bool);
impl Alerts for Screen<'_> {
    fn show(&mut self, ask: &Ask) -> bool {
        assert!(self.0.is_none(), "two alerts at once");
        if self.2 {
            return false;
        }
        *self.0 = Some(ask.clone());
        self.1.push(ask.clone());
        true
    }
    fn close(&mut self) {
        assert!(self.0.take().is_some(), "no alert to close");
    }
}

fn name(k: u16) -> String {
    key_label(k, |_| 0)
}
fn row(tab: usize, name: &str) -> usize {
    ROWS.iter().position(|r| usize::from(r.tab) == tab && r.name == name).unwrap_or_else(|| panic!("{name}"))
}
fn set(name: &str) -> Item {
    ROWS.len() + SETTINGS.iter().position(|s| s.name == name).unwrap()
}
fn code(name: &str) -> u16 {
    key_code(name).unwrap()
}

impl Pc {
    fn new(file: &str, letters: [u8; 26]) -> Pc {
        let mut p = Pc {
            ui: Ui::new(), d: Driver::default(), file: file.into(), now: 10_000, letters, down: vec![], wheel: 0, accept: false, focus: None,
            alert: None, seen: vec![], open: true, writable: true, writes: 0, no_alerts: false, listeners: true, other: false,
        };
        p.load();
        p.ui.opened(&mut Screen(&mut p.alert, &mut p.seen, false));
        p.run(5);
        p
    }
    fn stock() -> Pc {
        Pc::new(STOCK, US)
    }
    fn load(&mut self) {
        self.d.loaded(&self.file, &Config::parse(&self.file).0.mouse, self.letters);
    }
    fn run(&mut self, frames: usize) {
        for _ in 0..frames {
            self.now += 16;
            let (down, letters) = (self.down.clone(), self.letters);
            let is = |k: Option<u16>| match k {
                Some(k) => Some(k).filter(|k| down.contains(k)),
                None => candidates().find(|k| down.contains(k)),
            };
            // The game gets no accept while a key is asked for.
            let accept = self.accept && !self.d.capturing(self.now);
            if let Some(c) = self.d.step(&mut self.ui, self.now, accept, &is, self.wheel, &|| letters, &name) {
                if !crate::rekey::live(&Config::parse(&self.file).0, &Config::parse(&c.text).0, self.listeners) {
                    self.d.refused(&mut self.ui);
                    continue;
                }
                self.writes += usize::from(self.writable);
                self.d.written(&mut self.ui, &c, self.writable);
                if self.writable {
                    self.file = c.text;
                    self.load();
                }
            }
            self.wheel = 0;
            if self.open {
                let next = self.ui.screen(self.now, self.focus, self.other, &mut Screen(&mut self.alert, &mut self.seen, self.no_alerts));
                if let Some(item) = next {
                    let v = (self.labels().settings[item - ROWS.len()] + 1) % 3;
                    self.ui.want(Do::Set(item, v));
                }
            }
        }
    }
    fn accept(&mut self, item: Item) {
        self.focus = Some(item);
        self.accept = true;
        self.run(3);
        self.accept = false;
        self.run(3);
    }
    fn press(&mut self, key: u16) {
        self.down = vec![key];
        self.run(5);
        self.down.clear();
        self.run(5);
    }
    /// The player presses a button of the alert: it is down then.
    fn answer(&mut self, yes: bool) {
        let a = self.alert.take().expect("an alert");
        assert!(!(if yes { a.yes } else { a.no }).is_empty(), "that button isn't there");
        self.ui.answered(self.now, yes);
        self.run(3);
    }
    fn labels(&self) -> Labels {
        self.d.labels(&name)
    }
    fn key(&self, row: usize) -> String {
        self.labels().keys[row].clone()
    }
    fn settle(&mut self) {
        self.run(60);
    }
}

#[test]
fn every_row_is_on_the_page_once() {
    let everything: BTreeSet<Item> = (0..ROWS.len() + SETTINGS.len()).collect();
    let mut seen = BTreeSet::new();
    for t in 0..=MOUSE_TAB {
        let g = groups(Some(t));
        assert!(!g.is_empty(), "{} is empty", tab_name(t));
        let titles: BTreeSet<&String> = g.iter().map(|g| &g.0).collect();
        assert_eq!(titles.len(), g.len(), "{}: a title twice would be one group in the game", tab_name(t));
        for item in g.iter().flat_map(|g| &g.1) {
            assert!(seen.insert(*item), "{} twice", label_of(*item));
        }
    }
    assert_eq!(seen, everything);
    let one = groups(None);
    assert_eq!(one.iter().flat_map(|g| g.1.iter().copied()).collect::<BTreeSet<_>>(), everything);
    let titles: BTreeSet<&String> = one.iter().map(|g| &g.0).collect();
    assert_eq!(titles.len(), one.len());
    for item in everything {
        assert!(!label_of(item).is_empty() && help_of(item).ends_with('.'), "{}", label_of(item));
    }
}

#[test]
fn a_tab_never_has_more_rows_than_the_game_can_hold() {
    let everything: Vec<Item> = (0..ROWS.len() + SETTINGS.len()).collect();
    for apart in [true, false] {
        for room in [1, 5, 12, 20, 30, 60, 1000] {
            let pages = pages(apart, room);
            assert!(pages.iter().all(|p| (1..=room).contains(&p.len())), "{room}");
            let items: Vec<Item> = pages.iter().flat_map(|p| p.groups.iter().flat_map(|g| g.1.clone())).collect();
            assert_eq!(items, everything, "in order, each once");
            let names: BTreeSet<&String> = pages.iter().map(|p| &p.name).collect();
            assert_eq!(names.len(), pages.len());
        }
    }
    let names: Vec<String> = pages(true, 60).into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["On Foot", "Combat", "Vehicles", "Aircraft", "Menus", "Minigames", "Mouse"]);
}

#[test]
fn a_question_goes_away_with_a_click_and_the_menu_behind_hears_nothing() {
    for yes in [true, false] {
        let mut p = Pc::stock();
        let (phone, ping) = (row(0, "Phone"), row(0, "Ping"));
        let was = p.key(phone);
        p.accept(phone);
        p.press(code("B"));
        p.settle();
        assert_eq!(p.alert.as_ref().map(|a| a.yes), Some("Swap"));
        assert!(!p.d.capturing(p.now), "the alert hears the keys");
        // The button of the mouse stays down a while.
        p.down = vec![code("Mouse1")];
        p.ui.clicked(p.now, yes);
        p.ui.clicked(p.now, !yes);
        p.run(20);
        assert!(p.alert.is_none(), "it is gone");
        assert!(p.d.capturing(p.now), "the press isn't for the menu");
        p.down.clear();
        p.run(10);
        assert!(p.d.capturing(p.now), "nor right after");
        p.settle();
        assert!(!p.d.capturing(p.now));
        assert!(p.alert.is_none());
        assert_eq!(p.key(phone) == "B", yes);
        assert_eq!(p.key(ping) == was, yes);
        // And it all works again.
        p.accept(phone);
        assert!(p.alert.is_some());
    }
}

#[test]
fn a_key_that_never_goes_up_doesnt_keep_the_game_deaf() {
    let mut p = Pc::stock();
    p.accept(row(0, "Phone"));
    p.press(code("B"));
    p.settle();
    p.down = vec![code("LCtrl")];
    p.answer(false);
    p.run(200);
    assert!(!p.d.capturing(p.now));
}

#[test]
fn a_click_takes_the_button_it_is_on() {
    let (yes, no) = ([1000.0, 900.0, 80.0, 30.0], [1160.0, 900.0, 100.0, 30.0]);
    let at = |x: f32, y: f32| button_at([Some(yes), Some(no)], 1920.0, x, y);
    assert_eq!(at(1040.0, 915.0), Some(true));
    assert_eq!(at(1200.0, 915.0), Some(false));
    // The keys' pictures, left of the words.
    assert_eq!(at(960.0, 915.0), Some(true));
    assert_eq!(at(1120.0, 915.0), Some(false));
    // Beside, above, below.
    for (x, y) in [(500.0, 915.0), (1400.0, 915.0), (1040.0, 700.0), (1200.0, 1000.0)] {
        assert_eq!(at(x, y), None);
    }
    // The other way round, close together: the words come before the picture.
    let near = [Some([1100.0, 900.0, 80.0, 30.0]), Some([1000.0, 900.0, 60.0, 30.0])];
    assert_eq!(button_at(near, 1920.0, 1055.0, 915.0), Some(false));
    assert_eq!(button_at([None, Some(no)], 1920.0, 1200.0, 915.0), Some(false));
    assert_eq!(button_at([None, None], 1920.0, 1200.0, 915.0), None);
}

#[test]
fn pengvin_key_names_follow_the_prompt_setting_without_remapping_input() {
    for (host, enabled) in [(false, true), (true, true), (true, false)] {
        let text = format!("[options]\npengvin_swap_yz_prompts = {}\npressure_key = Y\noverlay_key = Z\n", if enabled { "on" } else { "off" });
        let cfg = Config::parse_for_host(&text, host).0;
        let mut page = Driver::default();
        page.loaded(&text, &cfg.mouse, US);
        let names = page.labels(&|k| page_label(&cfg, k, |_| 0));
        for (item, key, swapped) in [("Pressure Meter", "Y", "Z"), ("Free the Mouse Cursor", "Z", "Y")] {
            let r = row(5, item);
            assert_eq!(page.keys[r], Some(code(key)));
            assert_eq!(names.keys[r], if host && enabled { swapped } else { key });
        }
        assert_eq!(page_label(&cfg, code("Num8"), |_| 0), "Numpad 8");
        assert_eq!(page.text, text);
    }
}

#[test]
fn keys_are_named_as_on_the_keyboard() {
    let french = |k: u16| match k {
        0xBA => u32::from('$'),
        0xDD => 0x8000_0000 | u32::from('^'),
        0xBF => u32::from('!'),
        0xC0 => u32::from('ù'),
        _ => 0,
    };
    assert_eq!(key_label(0xBA, french), "$");
    assert_eq!(key_label(0xDD, french), "^");
    assert_eq!(key_label(0xC0, french), "Ù");
    assert_eq!(key_label(0xDE, french), "'", "nothing said: the US name");
    assert_eq!(key_label(code("A"), french), "A");
    assert_eq!(key_label(code("Num8"), french), "Numpad 8");
    assert_eq!(key_label(code("F6"), french), "F6");
    let names: BTreeSet<String> = candidates().chain([WHEEL_UP, WHEEL_DOWN]).map(|k| key_label(k, |_| 0)).collect();
    assert_eq!(names.len(), candidates().count() + 2, "two keys with one name");
    assert!(names.iter().all(|n| !n.starts_with("vk")));
    // The plain modifiers come with the left / right ones, which are the keys' names.
    for bare in [0x10, 0x11, 0x12] {
        assert!(!candidates().any(|k| k == bare));
    }
    assert!(!candidates().any(|k| spare(k) || k == WHEEL_UP || k == WHEEL_DOWN));
}

#[test]
fn a_free_key_is_taken_at_once() {
    let mut p = Pc::stock();
    let jump = row(0, "Jump / Climb");
    p.accept(jump);
    let a = p.alert.clone().expect("asked for a key");
    assert_eq!((a.title, a.yes, a.no), ("Press the key you want", "", ""));
    assert!(a.body.contains("Jump") && a.body.contains("Esc"), "{}", a.body);
    assert_eq!(p.key(jump), "Press a key");
    assert!(p.d.capturing(p.now));
    p.press(code("F8"));
    assert_eq!(p.alert, None);
    assert_eq!(p.key(jump), "F8");
    assert!(p.labels().changed[jump]);
    assert_eq!((p.writes, p.seen.len()), (1, 1));
    // The game gets its keys back a moment later.
    assert!(p.d.capturing(p.now));
    p.settle();
    assert!(!p.d.capturing(p.now));
}

/// The questions in another language; the log and the file stay as they are.
#[test]
fn a_question_in_french() {
    use crate::lang::{with, Language};
    let run = || {
        let mut p = Pc::stock();
        let jump = row(0, "Jump / Climb");
        p.accept(jump);
        let body = p.alert.clone().expect("asked for a key").body;
        p.press(code("F8"));
        (body, p.file.clone())
    };
    let (english, file) = run();
    let (french, same) = with(Language::French, run);
    assert!(english.starts_with("For \"Jump / Climb\". It is on Space now."), "{english}");
    assert!(french.starts_with("Pour \"Sauter / Grimper\". Touche actuelle : Espace."), "{french}");
    assert_eq!(file, same);
    with(Language::French, || {
        assert_eq!(full_name(row(0, "Sprint"), None), "Sprint (On Foot)");
        assert_eq!(shown_name(row(0, "Sprint"), None), "Sprinter (À pied)");
    });
}

#[test]
fn a_swap_is_asked_first() {
    let mut p = Pc::stock();
    let was = p.file.clone();
    // Two functions that only have each other in the way.
    let two = |&(a, b): &(usize, usize)| p.d.keys[b].is_some_and(|k| matches!(rebind::plan(&p.file, &p.d.stock_keys, a, k), Plan::Move(m) if m.len() == 2));
    let (one, other) = (0..ROWS.len()).flat_map(|a| (0..ROWS.len()).map(move |b| (a, b))).find(two).unwrap();
    let (old, theirs, k) = (p.key(one), p.key(other), p.d.keys[other].unwrap());
    for yes in [false, true] {
        p.accept(one);
        p.press(k);
        let a = p.alert.clone().expect("asked");
        assert_eq!((a.title, a.yes, a.no), ("Swap the two keys?", "Swap", "Cancel"));
        assert_eq!(a.body, format!("{theirs} is already used. If you swap: {theirs} is for {}, and {old} is for {}.", full_name(one, Some(one)), full_name(other, Some(one))));
        assert_eq!(p.key(one), old, "nothing before the answer");
        p.answer(yes);
        if !yes {
            assert_eq!((&p.file, p.writes), (&was, 0));
        }
        p.settle();
    }
    assert_eq!((p.key(one), p.key(other)), (theirs, old));
}

/// The questions stay readable however many functions move.
#[test]
fn a_question_fits() {
    let mut p = Pc::stock();
    let mut longest = String::new();
    for r in 0..ROWS.len() {
        for k in candidates().step_by(3) {
            if let Plan::Move(m) = rebind::plan(&p.file, &p.d.stock_keys, r, k) {
                if m.len() > 1 {
                    let mut ui = Ui::new();
                    p.d.put(&mut ui, r, k, &name);
                    let body = ui.ask.unwrap().body;
                    if body.len() > longest.len() {
                        longest = body;
                    }
                }
            }
        }
    }
    println!("{longest}");
    assert!(longest.len() < 260, "{longest}");
}

#[test]
fn a_key_that_cant_be_had_says_why() {
    let mut p = Pc::stock();
    let jump = row(0, "Jump / Climb");
    p.accept(jump);
    p.wheel = 1;
    p.run(1);
    p.run(3);
    let a = p.alert.clone().expect("said");
    assert_eq!((a.title, a.yes, a.no), ("This key can't be used here", "Choose Another Key", "Cancel"));
    assert!(a.body.starts_with("Mouse Wheel Up is used by "), "{}", a.body);
    p.settle();
    p.answer(true);
    assert_eq!(p.alert.as_ref().unwrap().title, "Press the key you want", "and asks again");
    p.press(code("F8"));
    assert_eq!(p.key(jump), "F8");
}

#[test]
fn esc_and_time_change_nothing() {
    let mut p = Pc::stock();
    let (jump, was) = (row(0, "Jump / Climb"), p.file.clone());
    p.accept(jump);
    p.press(ESC);
    assert_eq!(p.alert, None);
    assert!(p.d.capturing(p.now), "the menu must not see the Esc");
    p.settle();
    p.accept(jump);
    assert!(p.alert.is_some());
    p.run(1_000);
    assert_eq!(p.alert, None, "given up");
    assert!(!p.d.capturing(p.now));
    assert_eq!((&p.file, p.writes), (&was, 0));
    assert_ne!(p.key(jump), "Press a key");
}

#[test]
fn the_key_that_opened_it_is_not_the_answer() {
    let mut p = Pc::stock();
    let jump = row(0, "Jump / Climb");
    p.focus = Some(jump);
    p.accept = true;
    p.down = vec![code("Enter")];
    p.run(20);
    assert_eq!(p.alert.as_ref().unwrap().title, "Press the key you want");
    p.accept = false;
    p.down.clear();
    p.run(3);
    p.press(code("F8"));
    assert_eq!(p.key(jump), "F8");
}

#[test]
fn only_the_first_fresh_tap_after_release_reaches_the_visible_question() {
    let tap = Tap::new();
    let key = code("1");
    let press = || tap.message(0x0100, usize::from(key), 0);
    let mut p = Pc::stock();
    p.down.push(code("Mouse1"));
    p.accept(row(0, "Move Forward"));
    tap.listen(p.d.listens_for_taps(&p.ui, p.now));
    press();
    assert_eq!(tap.first(), None);
    p.down.clear();
    p.run(2);
    tap.listen(p.d.listens_for_taps(&p.ui, p.now));
    tap.message(0x0100, usize::from(key), 1 << 30);
    tap.message(0x0104, usize::from(key), 1 << 29);
    tap.message(0x0101, usize::from(key), 0);
    for bad in ["LAlt", "F13", "Mouse1"] {
        tap.message(0x0100, usize::from(code(bad)), 0);
    }
    assert_eq!(tap.first(), None);
    press();
    tap.message(0x0101, usize::from(key), 0);
    tap.message(0x0100, usize::from(code("2")), 0);
    tap.listen(true);
    assert_eq!(tap.first(), Some(key));
    p.down.extend(tap.first());
    p.run(1);
    tap.listen(p.d.listens_for_taps(&p.ui, p.now));
    assert_eq!(tap.first(), None);
    p.down.clear();
    p.run(2);
    assert_eq!(p.alert.as_ref().unwrap().title, "Swap the two keys?");
    assert_eq!(p.writes, 0);
    press();
    assert_eq!(tap.first(), None);
}

#[test]
fn tap_candidates_follow_the_same_named_keyboard_keys_as_polling() {
    for key in 0u16..=255 {
        let tap = Tap::new();
        tap.listen(true);
        tap.message(0x0100, usize::from(key), 0);
        let expected = candidates().find(|&k| k == key && !crate::config::is_mouse_button(k) && !matches!(k, 0xA0..=0xA5));
        assert_eq!(tap.first(), expected);
    }
}

#[test]
fn a_tap_is_forgotten_on_focus_loss() {
    let tap = Tap::new();
    tap.listen(true);
    tap.message(0x0100, usize::from(code("1")), 0);
    tap.listen(false);
    tap.listen(true);
    assert_eq!(tap.first(), None);
}

#[test]
fn an_answer_is_not_a_press_on_the_row() {
    let mut p = Pc::stock();
    let jump = row(0, "Jump / Climb");
    p.ui.restore_all(p.now, false);
    p.run(2);
    assert_eq!(p.alert.as_ref().unwrap().title, "Restore every key?");
    p.accept(jump);
    assert_eq!(p.alert.as_ref().unwrap().title, "Restore every key?", "the row behind heard it");
    // Enter answers it: down in the same step as the answer.
    p.accept = true;
    p.answer(false);
    p.run(3);
    p.accept = false;
    p.run(3);
    assert_eq!(p.alert, None);
    p.settle();
    p.accept(jump);
    assert!(p.alert.is_some(), "later it is a press");
}

#[test]
fn a_focus_change_is_not_a_key_release() {
    for key in ["F8", "LAlt"] {
        let mut p = Pc::stock();
        let jump = row(0, "Jump / Climb");
        p.accept(jump);
        p.down = vec![code(key)];
        p.run(1);
        p.ui.lost_focus();
        p.down.clear();
        p.run(1);
        assert!(p.alert.is_none(), "no swap on Alt+Tab");
        assert_eq!(p.writes, 0);
        p.settle();
        assert!(!p.d.capturing(p.now));
        p.accept(jump);
        p.press(code("F8"));
        assert_eq!(p.key(jump), "F8");
    }
}

#[test]
fn a_queued_listen_cannot_take_a_key_from_an_overlay_or_a_closed_page() {
    let mut p = Pc::stock();
    let jump = row(0, "Jump / Climb");
    p.ui.want(Do::Listen(jump));
    p.ui.lost_focus();
    p.run(2);
    p.press(code("F8"));
    assert_eq!(p.writes, 0);
    p.settle();
    p.accept(jump);
    assert!(p.d.capturing(p.now));
    p.open = false;
    p.run(20);
    assert!(!p.ui.up(p.now));
    p.press(code("F8"));
    assert_eq!(p.writes, 0);
}

#[test]
fn leaving_the_page_ends_the_question() {
    let mut p = Pc::stock();
    p.accept(row(0, "Jump / Climb"));
    p.open = false;
    p.run(120);
    assert!(!p.d.capturing(p.now), "the game would have no keys");
    // A press elsewhere in the game's menus is nothing to the page.
    p.accept(row(0, "Jump / Climb"));
    p.open = true;
    p.ui.opened(&mut Screen(&mut p.alert, &mut p.seen, false));
    p.run(5);
    assert_eq!(p.alert, None);
}

#[test]
fn restoring_one_and_all() {
    let mut p = Pc::stock();
    let (jump, stock) = (row(0, "Jump / Climb"), p.labels());
    assert!(!stock.changed.iter().any(|&c| c), "the stock file is all defaults");
    p.accept(jump);
    p.press(code("F8"));
    p.settle();
    p.ui.want(Do::Restore(jump));
    p.run(3);
    assert_eq!(p.labels(), stock);
    // Several, and a mouse setting.
    for (r, k) in [("Jump / Climb", "F8"), ("Sprint", "F9")] {
        p.accept(row(0, r));
        p.press(code(k));
        p.settle();
    }
    p.ui.want(Do::Set(set("sensitivity"), 170));
    p.settle();
    p.ui.restore_all(p.now, false);
    p.run(3);
    p.answer(false);
    assert_eq!(p.key(jump), "F8");
    p.settle();
    p.ui.restore_all(p.now, false);
    p.run(3);
    p.answer(true);
    let now = p.labels();
    assert_eq!(now.keys, stock.keys);
    assert_eq!(now.settings[0], 170, "the mouse keeps its settings");
    p.settle();
    p.ui.restore_all(p.now, true);
    p.run(3);
    assert_eq!(p.alert.as_ref().unwrap().title, "Restore the mouse settings?");
    p.answer(true);
    assert_eq!(p.labels(), stock);
}

/// "Restore all" as the game does it: its own question first, then a press on one of its buttons.
fn games_question(p: &mut Pc, mouse: bool, yes: bool) {
    p.other = true;
    p.run(60);
    // The press that answers it, seen by the step too.
    p.accept = yes;
    p.run(6);
    p.ui.other_answered(p.now, yes);
    p.other = false;
    if yes {
        p.ui.restore_all(p.now, mouse);
    }
    p.run(3);
    p.accept = false;
    p.settle();
}

#[test]
fn the_games_yes_restores_all_without_a_second_question() {
    let mut p = Pc::stock();
    let (jump, stock) = (row(0, "Jump / Climb"), p.labels());
    p.accept(jump);
    p.press(code("F8"));
    p.settle();
    p.ui.want(Do::Set(set("sensitivity"), 170));
    p.settle();
    let (writes, seen) = (p.writes, p.seen.len());
    games_question(&mut p, false, false);
    assert_eq!((p.writes, p.key(jump).as_str()), (writes, "F8"), "no is no");
    games_question(&mut p, false, true);
    assert_eq!((p.writes, p.labels().keys), (writes + 1, stock.keys.clone()));
    assert_eq!(p.labels().settings[0], 170, "the mouse keeps its settings");
    games_question(&mut p, true, true);
    assert_eq!((p.writes, p.labels()), (writes + 2, stock));
    assert_eq!((p.seen.len(), &p.alert), (seen, &None), "nothing more was asked");
    // That yes was for one time: without the game's question ours comes.
    p.ui.restore_all(p.now, false);
    p.run(3);
    assert_eq!(p.alert.as_ref().unwrap().title, "Restore every key?");
}

#[test]
fn an_old_yes_to_the_game_is_not_one_to_restoring_all() {
    let mut p = Pc::stock();
    p.ui.other_answered(p.now, true);
    p.run(130);
    p.ui.restore_all(p.now, false);
    p.run(3);
    assert_eq!((p.writes, p.alert.as_ref().unwrap().title), (0, "Restore every key?"));
}

#[test]
fn the_rows_hear_nothing_behind_an_alert_of_the_games() {
    let mut p = Pc::stock();
    let jump = row(0, "Jump / Climb");
    p.other = true;
    p.run(60);
    for _ in 0..3 {
        p.accept(jump);
        assert!(p.alert.is_none() && !p.d.capturing(p.now), "the row behind asks for a key");
        p.press(code("Space"));
    }
    // The last press takes it down and is still held.
    p.accept = true;
    p.other = false;
    p.run(3);
    p.accept = false;
    p.run(3);
    assert_eq!((p.writes, &p.alert), (0, &None));
    p.settle();
    p.accept(jump);
    assert!(p.alert.is_some() && p.d.capturing(p.now), "later it is a press");
    // One that comes up while a key is asked for: that question is over.
    p.other = true;
    p.run(3);
    p.press(code("F8"));
    p.settle();
    assert_eq!((p.writes, &p.alert), (0, &None));
    assert!(!p.d.capturing(p.now));
}

#[test]
fn a_function_that_ships_without_a_key_goes_back_to_none() {
    let mut p = Pc::stock();
    let r = ROWS.iter().position(|r| r.option == "overlay_key").unwrap();
    assert_eq!(p.key(r), "Not set");
    p.ui.want(Do::Restore(r));
    p.run(3);
    assert_eq!(p.writes, 0);
    p.accept(r);
    assert!(p.alert.as_ref().unwrap().body.contains("It has no key now."));
    p.press(code("F10"));
    p.settle();
    assert_eq!(Config::parse(&p.file).0.overlay_key, Some(code("F10")));
    p.ui.want(Do::Restore(r));
    p.run(3);
    assert_eq!((p.key(r).as_str(), Config::parse(&p.file).0.overlay_key), ("Not set", None));
}

#[test]
fn a_french_keyboard_has_its_own_defaults() {
    let mut p = Pc::new(&rebind::stock_for(STOCK, &AZERTY), AZERTY);
    assert_eq!(p.key(row(0, "Move Forward")), "Z");
    assert!(!p.labels().changed.iter().any(|&c| c));
    // The stock file on a French keyboard: the letters that moved are offered back.
    let p2 = Pc::new(STOCK, AZERTY);
    assert!(p2.labels().changed[row(0, "Move Forward")]);
    // Another layout by the time the page opens again.
    p.letters = US;
    p.ui.opened(&mut Screen(&mut p.alert, &mut p.seen, false));
    p.run(2);
    assert!(p.labels().changed[row(0, "Move Forward")]);
}

#[test]
fn mouse_settings_go_into_the_file() {
    let mut p = Pc::stock();
    let was = p.labels().settings;
    // A slider on the move: written once it stops.
    for v in (110..=200).step_by(10) {
        p.ui.want(Do::Set(set("sensitivity"), v));
        p.run(2);
        assert_eq!(p.labels().settings[0], v);
    }
    assert_eq!(p.writes, 0);
    p.settle();
    assert_eq!((p.writes, Config::parse(&p.file).0.mouse.sensitivity), (1, 2.0));
    for (i, s) in SETTINGS.iter().enumerate() {
        let v = match s.kind { Kind::Percent(..) => 130, Kind::Switch => 1 - was[i], Kind::Choice => (was[i] + 1) % 3 };
        p.ui.want(Do::Set(ROWS.len() + i, v));
        p.settle();
        let (cfg, notes) = Config::parse(&p.file);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(value_in(&cfg.mouse, s), v, "{}", s.name);
        assert!(p.labels().changed[ROWS.len() + i], "{}", s.name);
        p.ui.want(Do::Restore(ROWS.len() + i));
        p.settle();
        assert_eq!(p.labels().settings[i], value_in(&Config::parse(STOCK).0.mouse, s), "{}", s.name);
    }
    // Accept on a list goes to its next choice; on a switch or a number the game does it.
    let auto = set("vehicle_auto_center");
    p.accept(auto);
    p.settle();
    assert_eq!(p.labels().settings[auto - ROWS.len()], (was[auto - ROWS.len()] + 1) % 3);
    let writes = p.writes;
    p.accept(set("sensitivity"));
    p.accept(set("invert_y"));
    p.settle();
    assert_eq!((p.writes, p.alert.clone()), (writes, None));
}

#[test]
fn every_percentage_reads_back() {
    for s in SETTINGS.iter().filter(|s| matches!(s.kind, Kind::Percent(..))) {
        for v in 5..=1000 {
            let text = format!("[mouse]\n{} = {}\n", s.name, value_text(s, v));
            let (cfg, notes) = Config::parse(&text);
            assert!(notes.is_empty(), "{notes:?}");
            assert_eq!(value_in(&cfg.mouse, s), v, "{text}");
        }
    }
    assert_eq!(ends(&SETTINGS[0], 700), (10, 700));
    assert_eq!(ends(&SETTINGS[0], 5), (5, 400));
}

#[test]
fn a_file_that_cant_be_written_is_said() {
    let mut p = Pc::stock();
    p.writable = false;
    let (jump, was) = (row(0, "Jump / Climb"), p.labels());
    p.accept(jump);
    p.press(code("F8"));
    let a = p.alert.clone().unwrap();
    assert_eq!((a.title, a.yes), ("Nothing was changed", "OK"));
    assert_eq!(p.labels(), was);
    p.answer(true);
    assert_eq!(p.alert, None);
}

#[test]
fn without_alerts_the_row_still_works() {
    let mut p = Pc::stock();
    p.no_alerts = true;
    let jump = row(0, "Jump / Climb");
    p.accept(jump);
    assert_eq!(p.key(jump), "Press a key");
    p.press(code("F8"));
    assert_eq!(p.key(jump), "F8");
    p.settle();
    // A question that can't be asked is a no.
    p.ui.restore_all(p.now, false);
    p.run(5);
    assert_eq!(p.key(jump), "F8");
}

#[test]
fn an_ansi_file_keeps_its_letters() {
    let text = file_text(b"# r\xE9glages\n[mouse]\nsensitivity = 1.5\n".to_vec());
    assert_eq!(text, "# réglages\n[mouse]\nsensitivity = 1.5\n");
    assert_eq!(file_text("# réglages".as_bytes().to_vec()), "# réglages");
}

/// Every key on every function through the questions: never two alerts, never a wait that stays,
/// and the page always says what the file says.
#[test]
fn any_order_of_presses_holds() {
    let mut seed = 7u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % n
    };
    let keys: Vec<u16> = candidates().collect();
    let mut p = Pc::stock();
    for _ in 0..1000 {
        match next(12) {
            0 => p.ui.restore_all(p.now, next(2) == 0),
            1 => p.ui.want(Do::Restore(next(ROWS.len() + SETTINGS.len()))),
            2 => p.press(keys[next(keys.len())]),
            3 => p.wheel = next(3) as i32 - 1,
            4 => {
                p.ui.opened(&mut Screen(&mut p.alert, &mut p.seen, false));
            }
            5 => p.run(next(70)),
            _ if p.alert.is_none() => p.accept(next(ROWS.len() + SETTINGS.len())),
            _ => match p.alert.clone().unwrap() {
                a if a.yes.is_empty() => p.press(keys[next(keys.len())]),
                a => p.answer(next(4) != 0 || a.no.is_empty()),
            },
        }
        p.run(2);
        let (cfg, notes) = Config::parse(&p.file);
        assert!(notes.is_empty(), "{notes:?}");
        assert!(cfg.mouse.sensitivity > 0.0);
        assert_eq!(p.d.keys, rebind::keys(&p.file));
    }
    p.run(1_200);
    if p.alert.as_ref().is_some_and(|a| !a.no.is_empty()) {
        p.answer(false);
    }
    p.settle();
    assert!(!p.d.capturing(p.now));
    assert!(p.writes > 50 && p.seen.len() > 100, "{} writes, {} alerts", p.writes, p.seen.len());
}

#[test]
fn only_the_exact_utf8_file_can_be_edited() {
    for (bytes, can_save) in [
        (&b"# r\xe9glages\r\n[foot]\n"[..], false),
        (b"# a\0b", false),
        ("# réglages\r\n[foot]\n".as_bytes(), true),
    ] {
        let p = Pc::new(&file_text(bytes.to_vec()), US);
        assert_eq!(p.d.matches_file(bytes), can_save);
        assert!(!p.d.matches_file(b"# different"));
    }
}

#[test]
fn restoring_the_mouse_also_requires_a_backup() {
    let mut p = Pc::stock();
    p.ui.answers.push((About::AllMouse, true));
    let change = p.d.step(&mut p.ui, p.now, false, &|_| None, 0, &|| US, &name).unwrap();
    assert!(change.keep_old);
}

#[test]
fn a_mouse_slider_waiting_to_settle_cannot_replace_a_reloaded_file() {
    let mut p = Pc::stock();
    p.ui.want(Do::Set(set("sensitivity"), 170));
    p.run(1);
    assert_eq!(p.writes, 0);
    p.file = rebind::with_mouse(&p.file, "sensitivity", "2.5");
    let fresh = p.file.clone();
    p.load();
    p.settle();
    assert_eq!(p.writes, 0);
    assert_eq!(p.file, fresh);
    assert_eq!(p.alert.as_ref().unwrap().title, "Bindings changed");
    p.answer(true);
    p.ui.want(Do::Set(set("sensitivity"), 180));
    p.settle();
    assert_eq!(p.writes, 1);
    assert_eq!(Config::parse(&p.file).0.mouse.sensitivity, 1.8);
}

#[test]
fn a_restore_question_is_not_consent_to_reset_a_newly_loaded_profile() {
    let mut p = Pc::stock();
    p.ui.restore_all(p.now, false);
    p.run(3);
    p.file = p.file.replacen("Space = JUMP", "F9 = JUMP", 1);
    assert_ne!(p.file, STOCK);
    let fresh = p.file.clone();
    p.load();
    p.answer(true);
    p.settle();
    assert_eq!(p.writes, 0);
    assert_eq!(p.file, fresh);
}

#[test]
fn a_binding_written_here_keeps_a_pending_slider() {
    let mut p = Pc::stock();
    p.ui.want(Do::Set(set("sensitivity"), 170));
    p.run(1);
    p.accept(row(0, "Jump / Climb"));
    p.press(code("F8"));
    p.settle();
    assert_eq!(p.writes, 2);
    assert_eq!(p.key(row(0, "Jump / Climb")), "F8");
    assert_eq!(Config::parse(&p.file).0.mouse.sensitivity, 1.7);
}

/// The stock file without `action` in [native], as a player's own file may have it.
fn without_native(action: &str) -> String {
    let mut native = false;
    STOCK.lines().map(|l| {
        if l.starts_with('[') {
            native = l.starts_with("[native]");
        }
        let Some((key, rest)) = l.split_once('=').filter(|_| native && !l.starts_with('#')) else { return format!("{l}\n") };
        let words: Vec<&str> = rest.split_whitespace().filter(|w| *w != action).collect();
        format!("{key}= {}\n", words.join(" "))
    }).collect()
}
fn is_refused(p: &Pc, file: &str) {
    assert_eq!(p.alert.as_ref().unwrap().title, "This needs the game closed");
    assert_eq!((p.writes, p.file.as_str()), (0, file));
}

#[test]
fn restoring_all_on_a_file_with_an_action_missing_saves_nothing() {
    let file = without_native("RELOAD");
    assert!(!Config::parse(&file).0.keybind.iter().any(|(a, _)| a == "RELOAD"));
    let mut p = Pc::new(&file, US);
    p.ui.answers.push((About::AllKeys, true));
    p.run(3);
    is_refused(&p, &file);
    p.answer(true);
    p.settle();
    // The page goes on: a key that can go live still does.
    let to = code("F9");
    p.accept(row(1, "Unarmed"));
    p.press(to);
    assert_eq!((p.writes, p.d.keys[row(1, "Unarmed")]), (1, Some(to)));
}

#[test]
fn an_unknown_build_changes_no_native_key_but_everything_else() {
    let mut p = Pc::stock();
    p.listeners = false;
    let native = ROWS.iter().position(|r| !r.native.is_empty() && r.name == "Phone").unwrap();
    p.accept(native);
    p.press(code("F9"));
    is_refused(&p, STOCK);
    p.answer(true);
    p.settle();
    p.accept(row(1, "Unarmed"));
    p.press(code("F9"));
    assert_eq!(p.writes, 1);
    assert_eq!(Config::parse(&p.file).0.keybind, Config::parse(STOCK).0.keybind);
}

#[test]
fn a_swap_is_saved_whole_or_not_at_all() {
    for listeners in [true, false] {
        let mut p = Pc::stock();
        p.listeners = listeners;
        let (a, b) = (ROWS.iter().position(|r| r.name == "Phone").unwrap(), ROWS.iter().position(|r| r.name == "Map").unwrap());
        let (ka, kb) = (p.d.keys[a].unwrap(), p.d.keys[b].unwrap());
        p.accept(a);
        p.press(kb);
        assert_eq!(p.alert.as_ref().unwrap().title, "Swap the two keys?");
        p.answer(true);
        if listeners {
            assert_eq!((p.writes, p.d.keys[a], p.d.keys[b]), (1, Some(kb), Some(ka)));
        } else {
            is_refused(&p, STOCK);
            assert_eq!((p.d.keys[a], p.d.keys[b]), (Some(ka), Some(kb)));
        }
    }
}
