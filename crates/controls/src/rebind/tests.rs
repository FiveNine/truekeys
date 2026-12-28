use super::table::*;
use super::*;
use crate::config::{Config, What};
use std::collections::{BTreeSet, HashMap};

const STOCK: &str = include_str!("../../../../config/truekeys.ini");
/// The stock file with plain line ends, whatever the checkout made of them.
fn plain() -> String {
    STOCK.replace('\r', "")
}
const AZERTY: [u8; 26] = *b"QBCDEFGHIJKLMNOPARSTUVZXYW";

/// The files the moves are tried on: the stock one, the stock one of a French keyboard, and any in
/// TRUEKEYS_TEST_INIS (separated by `;`).
fn files() -> Vec<(String, String)> {
    let mut v = vec![("stock".into(), STOCK.into()), ("azerty".into(), stock_for(STOCK, &AZERTY))];
    for p in std::env::var("TRUEKEYS_TEST_INIS").unwrap_or_default().split(';').filter(|p| !p.is_empty()) {
        v.push((p.into(), String::from_utf8_lossy(&std::fs::read(p).unwrap()).into_owned()));
    }
    v
}

fn row_named(tab: u8, name: &str) -> usize {
    ROWS.iter().position(|r| r.tab == tab && r.name == name).unwrap_or_else(|| panic!("{name}"))
}
fn code(name: &str) -> u16 {
    key_code(name).unwrap()
}

/// The situations tried: when functions count there, the state, and the layer in front.
const STATES: [(&str, u16, &str, bool, &str); 20] = [
    ("foot", FOOT, "foot", false, ""),
    ("swim", SWIM, "foot", false, ""),
    ("falling", PARA, "foot", false, ""),
    ("aim", AIM, "foot", true, ""),
    ("fists", FOOT, "foot", false, "melee"),
    ("wheel", WHEEL, "foot", false, "wheel"),
    ("wheel in a car", WHEEL, "car", false, "wheel"),
    ("pool ball", MINI, "foot", false, "pool_ball"),
    ("pool cue", MINI, "foot", false, "pool_cue"),
    ("minigame", MINI, "foot", false, ""),
    ("car", CAR, "car", false, ""),
    ("motorbike", CAR, "motorbike", false, ""),
    ("boat", CAR, "boat", false, ""),
    ("passenger", CAR, "passenger", false, ""),
    ("bicycle", BIKE, "bicycle", false, ""),
    ("heli", AIR, "heli", false, ""),
    ("plane", AIR, "plane", false, ""),
    ("radio", RADIO, "car", false, "radio"),
    ("talk", TALK, "car", false, "talk"),
    ("menu", MENU, "menu", false, ""),
];
const MAP_STATE: (&str, u16, &str, bool, &str) = ("map", MAP, "menu", false, "map");
fn states() -> impl Iterator<Item = (&'static str, u16, &'static str, bool, &'static str)> {
    STATES.into_iter().chain([MAP_STATE])
}

struct File {
    cfg: Config,
    when: HashMap<String, u16>,
    /// Actions of the functions a `key:` line is there for (a second look behind key also plays
    /// the wheel's music, as C does: nobody's wish, not kept).
    followed: BTreeSet<String>,
}
type Does = BTreeSet<String>;

impl File {
    fn new(text: &str) -> Self {
        let (cfg, notes) = Config::parse(text);
        assert!(notes.iter().all(|n| n.contains("unknown mouse setting")), "{notes:?}");
        let mut when = HashMap::new();
        for (bits, words) in ROWS.iter().map(|r| (r.when, r.native)).chain(FIXED.iter().copied()) {
            for w in words.split_whitespace() {
                when.insert(canonical_action(w), bits);
            }
        }
        let meant = ["LOOK_BEHIND", "OPEN_WHEEL_MENU", "GAME_MENU_ACCEPT", "GAME_MENU_CANCEL", "GAME_MENU_EXTRA_OPTION", "FRONTEND_X", "FRONTEND_RB"];
        let rows = ROWS.iter().map(|r| r.native).filter(|n| n.split_whitespace().any(|w| meant.contains(&w)));
        let followed = rows.chain(FIXED.iter().filter(|f| f.0 & MENU != 0).map(|f| f.1)).flat_map(str::split_whitespace).map(canonical_action).collect();
        File { cfg, when, followed }
    }
    fn chain(&self, s: (&str, u16, &str, bool, &str)) -> Vec<usize> {
        let chain = self.cfg.chain(s.2, s.3);
        if s.4.is_empty() { chain } else { self.cfg.with_layer(chain, s.4) }
    }
    fn native(&self, bit: u16, key: u16) -> Does {
        self.cfg.keybind.iter().filter(|(a, k)| *k == key && self.when.get(a).is_none_or(|w| w & bit != 0)).map(|(a, _)| a.clone()).collect()
    }
    /// What `targets` do, `key:` followed to that key's native actions.
    fn targets(&self, bit: u16, targets: &[crate::config::Target], own: u16) -> Does {
        let mut out = Does::new();
        for t in targets {
            let how = format!("{}{}{}{}", u8::from(t.tap), u8::from(t.short), u8::from(t.toggle), u8::from(t.hold));
            match &t.what {
                What::Key(k) if *k == own => {}
                What::Key(k) if spare(*k) => {
                    out.insert(format!("{how} {}", key_name(*k)));
                }
                What::Key(k) => out.extend(self.native(bit, *k).into_iter().filter(|a| self.followed.contains(a)).map(|a| format!("{how} {a}"))),
                w => {
                    out.insert(format!("{how} {w:?}"));
                }
            }
        }
        out
    }
    /// Everything `key` does in a state.
    fn does(&self, s: (&str, u16, &str, bool, &str), key: u16) -> Does {
        let chain = self.chain(s);
        let taken = is_mouse_button(key) && !matches!(s.4, "" | "melee") && self.cfg.binds_in(s.4, key);
        let targets = self.cfg.lookup(&chain, key).unwrap_or_default();
        let taken = taken && !targets.iter().any(|t| t.what == What::Key(key));
        let mut out = if taken { Does::new() } else { self.native(s.1, key) };
        out.extend(self.targets(s.1, targets, key));
        out
    }
}

/// What a function does in a state, as `text` has it.
fn row_does(text: &str, f: &File, doc: &Doc, row: usize, s: (&str, u16, &str, bool, &str)) -> Does {
    let p = place(doc, row);
    let Some(key) = p.key else { return Does::new() };
    let mut out: Does = ROWS[row].native.split_whitespace().map(canonical_action).filter(|a| ROWS[row].when & s.1 != 0 && f.cfg.keybind.iter().any(|(x, _)| x == a)).collect();
    let chain = f.chain(s);
    for &i in &p.lines {
        let b = &doc.binds[i];
        if let Some((sec, t)) = f.cfg.lookup_with_source(&chain, b.key) {
            if sec == b.section {
                out.extend(f.targets(s.1, t, b.key));
            }
        }
    }
    let _ = (text, key);
    out
}

fn check(name: &str, text: &str, stock: &str, stock_keys: &[Option<u16>], row: usize, key: u16) -> Option<usize> {
    let Plan::Move(moves) = plan(text, stock_keys, row, key) else { return None };
    let before = keys(text);
    let new = apply(text, stock, &moves);
    let what = format!("{name}: {} ({}) -> {}", ROWS[row].name, before[row].map_or("-".into(), key_name), key_name(key));
    let after = keys(&new);
    for r in 0..ROWS.len() {
        let want = moves.iter().find(|m| m.0 == r).map_or(before[r], |m| Some(m.1));
        assert_eq!(after[r], want, "{what}: {} is elsewhere", ROWS[r].name);
    }
    let (f0, f1) = (File::new(text), File::new(&new));
    let (d0, d1) = (Doc::new(text), Doc::new(&new));
    let mut touched = vec![key];
    touched.extend(before[row]);
    let mut all = f0.cfg.keys();
    all.extend(f1.cfg.keys());
    all.sort_unstable();
    all.dedup();
    // An older file can have a function's actions on two keys: on the new one they come together.
    let gathered: Does = moves.iter().filter(|m| before[m.0].is_some()).flat_map(|m| ROWS[m.0].native.split_whitespace().map(canonical_action).filter(|a| d0.native_key(a).is_some_and(|k| Some(k) != before[m.0])).collect::<Vec<_>>()).collect();
    let but = |d: Does| -> Does { d.into_iter().filter(|a| !gathered.contains(a.rsplit(' ').next().unwrap_or(a))).collect() };
    for s in states() {
        for &k in all.iter().filter(|k| !touched.contains(k) && !spare(**k)) {
            assert_eq!(but(f0.does(s, k)), but(f1.does(s, k)), "{what}: {} changed too ({})", key_name(k), s.0);
        }
        let rows: Vec<Does> = (0..ROWS.len()).map(|r| if after[r].is_some_and(|k| touched.contains(&k)) { row_does(text, &f0, &d0, r, s) } else { Does::new() }).collect();
        for r in 0..ROWS.len() {
            let Some(k) = after[r].filter(|k| touched.contains(k)) else { continue };
            // It does all it did, on its key.
            if ROWS[r].when & s.1 != 0 {
                let now = f1.does(s, k);
                let had = f0.does(s, before[r].unwrap_or(0));
                let lost: Vec<&String> = rows[r].iter().filter(|a| had.contains(*a) && !now.contains(*a)).collect();
                assert!(lost.is_empty(), "{what}: {} lost {lost:?} ({})\n{}", ROWS[r].name, s.0, diff(text, &new));
            }
        }
        for &k in &touched {
            // Nothing fires there but the functions on it now, and what no function owns.
            let was = f0.does(s, k);
            let now = f1.does(s, k);
            let new_rows: Does = (0..ROWS.len()).filter(|&r| after[r] == Some(k)).flat_map(|r| row_does(&new, &f1, &d1, r, s)).collect();
            let old_rows: Does = (0..ROWS.len()).filter(|&r| before[r] == Some(k)).flat_map(|r| row_does(text, &f0, &d0, r, s)).collect();
            let strange: Vec<&String> = now.iter().filter(|a| !new_rows.contains(*a) && !(was.contains(*a) && !old_rows.contains(*a))).collect();
            assert!(strange.is_empty(), "{what}: {} also does {strange:?} ({})\n{}", key_name(k), s.0, diff(text, &new));
        }
    }
    // Two functions of one situation only share a key the stock file has them on together, or that
    // they shared already.
    for a in 0..ROWS.len() {
        for b in 0..a {
            if after[a].is_some() && after[a] == after[b] && ROWS[a].when & ROWS[b].when != 0 {
                assert!(stock_keys[a] == stock_keys[b] || before[a] == before[b], "{what}: {} and {} share a key", ROWS[a].name, ROWS[b].name);
            }
        }
    }
    // And back again, unless an older file had functions together that now have a key each: coming
    // back to that key is a swap then, which is asked first.
    let together = |a: usize, b: usize| before[a].is_some_and(|k| touched.contains(&k)) && before[a] == before[b] && ROWS[a].when & ROWS[b].when != 0 && stock_keys[a] != stock_keys[b];
    let parted = (0..ROWS.len()).any(|a| (0..a).any(|b| together(a, b)));
    if let Some(old) = before[row].filter(|_| !parted) {
        let Plan::Move(back) = plan(&new, stock_keys, row, old) else { panic!("{what}: no way back") };
        let again = apply(&new, stock, &back);
        let f2 = File::new(&again);
        assert_eq!(keys(&again), before, "{what}: and back");
        for s in states() {
            for &k in &touched {
                assert_eq!(but(f0.does(s, k)), but(f2.does(s, k)), "{what}: and back, {} ({})\n{}", key_name(k), s.0, diff(text, &again));
            }
        }
    }
    Some(moves.len())
}

fn diff(a: &str, b: &str) -> String {
    let (x, y): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let mut out = String::new();
    for l in x.iter().filter(|l| !y.contains(l)) {
        out += &format!("- {l}\n");
    }
    for l in y.iter().filter(|l| !x.contains(l)) {
        out += &format!("+ {l}\n");
    }
    out
}

/// Every function on every key a keyboard and a mouse have, on every file.
#[test]
fn a_function_on_two_keys_comes_together_on_the_new_one() {
    // As the file shipped before the medkit joined C.
    let old = STOCK.replacen(" MINIGAME_ARCADE_SURVIVOR_MEDKIT", "", 1).replacen("MINIGAME_ARCADE_SURVIVOR_SPRINT", "MINIGAME_ARCADE_SURVIVOR_SPRINT MINIGAME_ARCADE_SURVIVOR_MEDKIT", 1);
    let row = row_named(5, "Plunger / Lockpick 2");
    let f9 = key_code("F9").unwrap();
    let Plan::Move(moves) = plan(&old, &keys(STOCK), row, f9) else { panic!() };
    let new = apply(&old, STOCK, &moves);
    let new = Doc::new(&new);
    let key = |a: &str| new.native_key(a).map(key_name);
    assert_eq!(key("LOCKPICK_R3"), key("MINIGAME_ARCADE_SURVIVOR_MEDKIT"));
    assert_eq!(new.native_key("MINIGAME_USE_PLUNGER"), Some(f9));
    assert_eq!(key("MINIGAME_ARCADE_SURVIVOR_SPRINT").as_deref(), Some("LShift"));
}

#[test]
fn an_action_by_its_number_is_the_same_action() {
    // As files before 0.6.2 have the pool table's.
    let old = STOCK.replace("MINIGAME_POOL_REPOSITION_CUE_BALL_UD", "ID_2FE").replace("MINIGAME_POOL_REPOSITION_CUE_BALL_LR", "ID_2FF");
    assert_ne!(old, STOCK);
    for text in [STOCK, old.as_str()] {
        let doc = Doc::new(text);
        for name in ["Move Forward", "Move Back", "Move Left", "Move Right"] {
            let p = place(&doc, row_named(0, name));
            assert!(p.lines.iter().any(|&i| doc.binds[i].section == "pool_ball" && Some(doc.binds[i].key) == p.key), "{name}");
        }
    }
}

#[test]
fn every_function_on_every_key() {
    let candidates: Vec<u16> = (1u16..0xDF).filter(|&c| key_code(&key_name(c)) == Some(c) && !spare(c)).chain([WHEEL_UP, WHEEL_DOWN]).collect();
    for (name, text) in files() {
        let stock = if name == "stock" { STOCK.to_string() } else { stock_for(STOCK, &AZERTY) };
        let stock_keys = keys(&stock);
        let quick = std::env::var("TRUEKEYS_TEST_ALL").is_err();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let (moved, swapped) = std::thread::scope(|scope| {
            let work = || {
                let mut n = (0, 0);
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let (row, at) = (i / candidates.len(), i % candidates.len());
                    if row >= ROWS.len() {
                        return n;
                    }
                    // Without TRUEKEYS_TEST_ALL: one in 9, another one for each function.
                    if quick && i % 9 != row % 9 {
                        continue;
                    }
                    if let Some(m) = check(&name, &text, &stock, &stock_keys, row, candidates[at]) {
                        n.0 += 1;
                        n.1 += usize::from(m > 1);
                    }
                }
            };
            let t: Vec<_> = (0..10).map(|_| scope.spawn(work)).collect();
            t.into_iter().map(|t| t.join().unwrap()).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
        });
        println!("{name}: {moved} moves, {swapped} of them swaps");
        assert!(moved > 500 && swapped > 100, "{name}: {moved} {swapped}");
    }
}

/// One change after another on the same file, each checked as above, then every function put back on
/// its own key one by one.
#[test]
fn many_changes_in_a_row() {
    let candidates: Vec<u16> = (1u16..0xDF).filter(|&c| key_code(&key_name(c)) == Some(c) && !spare(c)).collect();
    std::thread::scope(|scope| {
        for seed in 1..=8u32 {
            let candidates = &candidates;
            scope.spawn(move || {
                let (stock, mut n) = (plain(), seed.wrapping_mul(0x9E37_79B9));
                let stock_keys = keys(&stock);
                let mut next = |of: usize| {
                    n ^= n << 13;
                    n ^= n >> 17;
                    n ^= n << 5;
                    n as usize % of
                };
                let mut text = stock.clone();
                for _ in 0..25 {
                    let (row, key) = (next(ROWS.len()), candidates[next(candidates.len())]);
                    if check("a row of changes", &text, &stock, &stock_keys, row, key).is_some() {
                        let Plan::Move(m) = plan(&text, &stock_keys, row, key) else { unreachable!() };
                        text = apply(&text, &stock, &m);
                    }
                }
                for _ in 0..4 {
                    for row in 0..ROWS.len() {
                        let Some(key) = stock_keys[row] else { continue };
                        if let Plan::Move(m) = plan(&text, &stock_keys, row, key) {
                            text = apply(&text, &stock, &m);
                        }
                    }
                }
                let away: Vec<&str> = keys(&text).iter().zip(&stock_keys).zip(ROWS).filter(|((a, b), _)| b.is_some() && a != b).map(|(_, r)| r.name).collect();
                assert!(away.is_empty(), "seed {seed}: not back: {away:?}");
                let (f0, f1) = (File::new(&stock), File::new(&text));
                for s in states() {
                    for k in f0.cfg.keys() {
                        assert_eq!(f0.does(s, k), f1.does(s, k), "seed {seed}: all back, {} ({})", key_name(k), s.0);
                    }
                }
            });
        }
    });
}

/// Every binding of the stock file belongs to a function of the page, or is known to stay.
#[test]
fn the_page_has_every_stock_binding() {
    let doc = Doc::new(STOCK);
    let mut seen = HashMap::new();
    for (n, words) in ROWS.iter().map(|r| (r.name, r.native)).chain(FIXED.iter().map(|f| ("fixed", f.1))) {
        for w in words.split_whitespace() {
            assert!(seen.insert(canonical_action(w), n).is_none(), "{w} is there twice");
        }
    }
    let missing: Vec<&String> = doc.binds.iter().filter(|b| b.section == "native" && !spare(b.key)).flat_map(|b| &b.words).filter(|w| !seen.contains_key(&canonical_action(w))).collect();
    assert!(missing.is_empty(), "{missing:?}");
    let there: BTreeSet<String> = doc.section("native").flat_map(|(_, b)| b.words.iter().map(|w| canonical_action(w))).collect();
    let gone: Vec<&String> = seen.keys().filter(|w| !there.contains(*w)).collect();
    assert!(gone.is_empty(), "not in the file: {gone:?}");
    let places: Vec<Place> = (0..ROWS.len()).map(|r| place(&doc, r)).collect();
    for (r, p) in places.iter().enumerate() {
        assert!(p.key.is_some() || ROWS[r].option == "overlay_key", "{} has no key", ROWS[r].name);
        // Every line it names is there, on its one key.
        let known: BTreeSet<&str> = p.lines.iter().chain(&p.dropped).map(|&i| doc.binds[i].section.as_str()).collect();
        for (s, _) in marks(r).filter(|(s, m)| !(*s == "aim" && m.starts_with("@LS_")) && !(*s == "common" && m.starts_with("INTERACT"))) {
            assert!(known.contains(s), "{}: nothing in [{s}]", ROWS[r].name);
        }
        for &i in &p.lines {
            assert_eq!(Some(doc.binds[i].key), p.key, "{}", ROWS[r].name);
        }
    }
    let mut owned = BTreeSet::new();
    for (r, p) in places.iter().enumerate() {
        for &i in p.lines.iter().chain(&p.dropped) {
            let first = owned.insert(i);
            assert!(first || p.dropped.contains(&i), "{}: [{}] {} is another function's too", ROWS[r].name, doc.binds[i].section, key_name(doc.binds[i].key));
        }
    }
    let left: Vec<String> = doc.binds.iter().enumerate().filter(|(i, b)| b.section != "native" && !b.words.is_empty() && !owned.contains(i)).map(|(_, b)| format!("[{}] {}", b.section, key_name(b.key))).collect();
    assert_eq!(left, [
        "[wheel] Mouse1", "[wheel] Mouse2", "[wheel] WheelUp", "[wheel] WheelDown", "[radio] WheelUp", "[radio] WheelDown", "[radio] Mouse1", "[radio] R", "[radio] Mouse2",
        "[radio_episodes] WheelUp", "[radio_episodes] WheelDown", "[talk] Mouse1", "[talk] Mouse2", "[radio_tabs] WheelUp", "[radio_tabs] WheelDown",
        "[menu] Esc", "[menu] Backspace", "[menu] Mouse2", "[menu] Enter", "[menu] Mouse1", "[menu] WheelUp", "[menu] WheelDown",
        "[photo] I", "[photo] K", "[photo] J", "[photo] L",
    ]);
    // The option's key and the action's are one.
    assert_eq!(doc.option("aim_key").unwrap().2, places[row_named(1, "Aim")].key);
}

#[test]
fn what_the_first_trial_got_wrong() {
    let stock_text = plain();
    let stock_text = stock_text.as_str();
    let stock = keys(stock_text);
    // Focus is two lines: both go.
    let focus = row_named(1, "Focus");
    let Plan::Move(m) = plan(stock_text, &stock, focus, code("Mouse4")) else { panic!() };
    assert_eq!(m, [(focus, code("Mouse4"))]);
    let new = apply(stock_text, stock_text, &m);
    assert!(new.contains("\nMouse4 = SPECIAL_ABILITY\nF14 = SPECIAL_ABILITY\n") && new.contains("\nMouse4 = key:F14 ") && !new.contains("\nCapsLock ="));
    // A file with the two apart: together again.
    let split = stock_text.replace("CapsLock = SPECIAL_ABILITY", "Mouse5 = SPECIAL_ABILITY");
    let new = apply(&split, stock_text, &[(focus, code("F5"))]);
    assert!(new.contains("\nF5 = SPECIAL_ABILITY\n") && new.contains("\nF5 = key:F14 "));
}

#[test]
fn a_taken_key_is_swapped_and_said() {
    let stock_text = STOCK;
    let stock = keys(stock_text);
    let (phone, ping) = (row_named(0, "Phone"), row_named(0, "Ping"));
    assert_eq!(plan(stock_text, &stock, phone, code("N")), Plan::Same);
    // B: ping on foot, and the boost in cars: the phone works in both.
    let Plan::Move(m) = plan(stock_text, &stock, phone, code("B")) else { panic!() };
    assert_eq!(m, [(phone, code("B")), (ping, code("N")), (row_named(2, "Boost"), code("N"))]);
    // Another situation's key can be shared.
    let boost = row_named(2, "Boost");
    let shoulder = row_named(1, "Switch Shoulder");
    assert_eq!(plan(stock_text, &stock, boost, code("0")), Plan::Move(vec![(boost, code("0"))]));
    let Plan::Move(m) = plan(stock_text, &stock, shoulder, code("H")) else { panic!() };
    // The answer key works in cars too, so the headlights go along with it, and the holster comes over.
    for (tab, name, to) in [(1, "Switch Shoulder", "H"), (0, "Negative Answer", "X"), (1, "Holster Weapon", "H"), (2, "Headlights / Change Seat", "H"), (2, "Duck", "H")] {
        assert!(m.contains(&(row_named(tab, name), code(to))) || name.starts_with("Head"), "{name}: {m:?}");
    }
    // Esc, the menus' own keys, the wheel.
    assert!(matches!(plan(stock_text, &stock, phone, ESC), Plan::Taken(_)));
    assert_eq!(plan(stock_text, &stock, row_named(4, "Accept"), code("Enter")), Plan::Taken("the menus".into()));
    assert!(matches!(plan(stock_text, &stock, phone, WHEEL_UP), Plan::Taken(_)));
    // A function without a key has none to give.
    let free = row_named(5, "Free the Mouse Cursor");
    assert_eq!(plan(stock_text, &stock, free, code("N")), Plan::Taken("Phone".into()));
    let new = apply(stock_text, stock_text, &[(free, code("F10"))]);
    assert_eq!(Config::parse(&new).0.overlay_key, Some(code("F10")));
}

#[test]
fn two_marks_on_one_key_hide_it_once_in_each_child() {
    let old = "[vehicle]\r\nK = layer:talk @STEER_LEFT\r\n[heli]\r\n[plane]\r\nK = custom\r\n[passenger]\r\n";
    let expected = "[vehicle]\r\nK = layer:talk @STEER_LEFT\r\n[heli]\r\nK =\r\n[plane]\r\nK = custom\r\n[passenger]\r\nK =\r\n";
    assert_eq!(hide(old, &[code("J")], "\r\n"), old);
    assert_eq!(hide(old, &[code("K")], "\r\n"), expected);
    assert_eq!(hide(expected, &[code("K")], "\r\n"), expected);
}

#[test]
fn a_function_the_file_lost_gets_its_stock_lines() {
    let stock_text = plain();
    let stock_text = stock_text.as_str();
    let gone: String = stock_text.split_inclusive('\n').filter(|l| !l.starts_with("N = PHONE") && !l.starts_with("X = tap:key:Tab")).collect();
    let gone = gone.replace("Tab = OPEN_WHEEL_MENU", "LAlt = OPEN_WHEEL_MENU");
    let (phone, holster) = (row_named(0, "Phone"), row_named(1, "Holster Weapon"));
    assert_eq!((keys(&gone)[phone], keys(&gone)[holster]), (None, None));
    let new = apply(&gone, stock_text, &[(phone, code("K"))]);
    let new = apply(&new, stock_text, &[(holster, code("F9"))]);
    assert_eq!((keys(&new)[phone], keys(&new)[holster]), (Some(code("K")), Some(code("F9"))));
    assert!(new.contains("\nF9 = tap:key:LAlt\n"));
}

#[test]
fn a_french_keyboard_has_the_keys_in_the_same_place() {
    // What the French keyboard has where the US one has A, B, C ... (M is a comma there).
    let mut at: [u16; 26] = core::array::from_fn(|n| u16::from(AZERTY[n]));
    at[12] = 0xBC;
    assert_eq!(letters(at), AZERTY);
    let fr = stock_for(STOCK, &AZERTY);
    let (us, k) = (keys(STOCK), keys(&fr));
    for (r, row) in ROWS.iter().enumerate() {
        let want = us[r].map(|c| if (0x41..=0x5A).contains(&c) { u16::from(AZERTY[usize::from(c - 0x41)]) } else { c });
        assert_eq!(k[r], want, "{}", row.name);
    }
    assert_eq!(k[row_named(0, "Move Forward")], Some(code("Z")));
    assert_eq!(k[row_named(0, "Map")], Some(code("M")));
    assert!(Config::parse(&fr).1.is_empty());
    assert_eq!(stock_for(STOCK, &letters(core::array::from_fn(|n| u16::from(b'A') + n as u16))), STOCK);
    // German: Y and Z. Dvorak has other signs on letters' places: as the US one.
    let mut de: [u16; 26] = core::array::from_fn(|n| u16::from(b'A') + n as u16);
    de.swap(24, 25);
    assert_eq!(letters(de)[24..], *b"ZY");
    de[0] = 0x4F;
    assert_eq!(letters(de)[24..], *b"YZ");
}

#[test]
fn restoring_every_key_keeps_the_other_settings() {
    let mine = apply(STOCK, STOCK, &[(row_named(0, "Phone"), code("F6")), (row_named(5, "Pressure Meter"), code("F7"))]);
    let mine = with_mouse(&mine, "sensitivity", "2.5").replace("\nlog = off", "\nlog = on").replace("\nkind.9 = boat", "\nkind.9 = boat\nkind.11 = heli");
    let new = restored(&mine, STOCK);
    assert_eq!(keys(&new), keys(STOCK));
    let (c, notes) = Config::parse(&new);
    assert!(notes.is_empty() && c.log && c.mouse.sensitivity == 2.5 && c.kind_section(11) == Some("heli"), "{notes:?}");
    assert_eq!(restored(STOCK, STOCK), STOCK);
    for (_, text) in files() {
        assert_eq!(keys(&restored(&text, STOCK)), keys(STOCK));
    }
}

#[test]
fn a_mouse_setting_changes_its_line_only() {
    let new = with_mouse(STOCK, "sensitivity", "1.4");
    assert_eq!(Config::parse(&new).0.mouse.sensitivity, 1.4);
    assert_eq!(diff(STOCK, &new), "- sensitivity = 1.0\n+ sensitivity = 1.4\n");
    let new = with_mouse("[mouse]\r\ninvert_y = false # up\r\n", "invert_y", "true");
    assert_eq!(new, "[mouse]\r\ninvert_y = true   # up\r\n");
    assert_eq!(with_mouse("[native]\nK = PHONE\n[mouse]\n", "invert_y", "true"), "[native]\nK = PHONE\n[mouse]\ninvert_y = true\n");
}

#[test]
fn mouse_changes_reach_the_setting_the_runtime_actually_uses() {
    let original = "[mouse]\nsensitivity = 1.4\nsensitivity = 1.1   # active\n";
    let text = with_mouse(original, "sensitivity", "2.3");
    let expected = "[mouse]\nsensitivity = 1.4\nsensitivity = 2.3   # active\n";
    assert_eq!(text, expected);
    assert_eq!(Config::parse(&text).0.mouse.sensitivity, 2.3);
}

#[test]
fn last_options_press_is_the_one_shown_changed_and_cleared() {
    let free = row_named(5, "Free the Mouse Cursor");
    let original = plain().replace("overlay_key =\n", "overlay_key = F6\noverlay_key = F7\n");
    assert_eq!(Config::parse(&original).0.overlay_key, Some(code("F7")));
    assert_eq!(keys(&original)[free], Some(code("F7")));
    let changed = apply(&original, STOCK, &[(free, code("F10"))]);
    assert!(changed.contains("overlay_key = F6\noverlay_key = F10\n"));
    assert_eq!(Config::parse(&changed).0.overlay_key, Some(code("F10")));
    let cleared = cleared(&changed, free).unwrap();
    assert_eq!(Config::parse(&cleared).0.overlay_key, None);
}

/// The page's own changes never ask the running game for another list: any function on a free or a
/// taken key, and every key restored.
#[test]
fn every_change_of_the_page_can_go_live() {
    for (name, text) in files() {
        let (before, stock) = (Config::parse(&text).0, keys(STOCK));
        let mut native = 0;
        for row in 0..ROWS.len() {
            for key in ["F9", "Mouse5"] {
                let Plan::Move(moves) = plan(&text, &stock, row, code(key)) else { continue };
                let after = Config::parse(&apply(&text, STOCK, &moves)).0;
                native += usize::from(after.keybind != before.keybind);
                assert!(crate::rekey::live(&before, &after, true), "{name}: {} on {key}", ROWS[row].name);
            }
        }
        assert!(native > 50, "{name}: {native}");
        assert!(crate::rekey::live(&before, &Config::parse(&restored(&text, STOCK)).0, true), "{name}: restore all");
    }
}
