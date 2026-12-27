//! Live display tests using the production publisher and local shared memory.
use super::super::{bindings::BindingsTab, test_shared};
use super::*;
use crate::app::game;
use publisher::{Mode, Publisher};
use wire::{Interest, Keys};

impl Publisher {
    fn sample(&mut self, now: u64, focused: bool, table: &[u8; 256], held: &[u16]) -> Option<Keys> {
        self.capture(now, focused, table, held, std::iter::empty())
    }
}

#[test]
fn display_only_mouse_input_skips_assigned_buttons_and_idle_editors() {
    let bound = [1, 4, 5, codes::WHEEL_UP];
    let extra = publisher::unbound_mouse(&bound, 1 << 2, -1, |vk| {
        assert_eq!(vk, 6);
        true
    });
    assert_eq!(extra.collect::<Vec<_>>(), [2, 6, codes::WHEEL_DOWN]);
    let mut game = Publisher::new(&"idle-pointer".encode_utf16().collect::<Vec<_>>());
    let idle = publisher::unbound_mouse(&[], 0, 1, |_| panic!("idle mouse read"));
    assert!(game.capture(1, true, &[0; 256], &[], idle).is_none());
}

impl Live {
    fn pressed(&self, key: &str) -> bool {
        self.pressed_code(code(key))
    }

    fn poll_now(&mut self, ctx: &egui::Context, session: Option<u64>) -> Option<&'static str> {
        self.next = Instant::now();
        self.poll(ctx, session)
    }
}

fn write_status(dir: &std::path::Path, id: u64) -> std::path::PathBuf {
    let path = dir.join(game::STATUS_FILE);
    std::fs::write(&path, format!("{} {id:016x}\n", game::LIVE_KEY)).unwrap();
    path
}

#[test]
fn follow_game() {
    let dir = std::env::temp_dir().join(format!("truekeys-live-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let folder = dir.to_string_lossy().into_owned();
    let status = write_status(&dir, wire::folder_id(folder.encode_utf16()));
    let session = game::presence(&dir).live();
    let mut game = Publisher::new(&format!("{folder}\\").encode_utf16().collect::<Vec<_>>());
    #[cfg(windows)]
    assert!(game
        .sample(platform::now(), true, &[0; 256], &[1])
        .is_none());
    let mut view = Live::default();
    let ctx = egui::Context::default();
    let mut table = [0; 256];
    table[0x5a] = 128;
    assert_eq!(view.poll_now(&ctx, session), None);
    // A Linux publisher requires a new request after attachment. This prevents
    // a stale tmpfs object from requesting input after the editor stops.
    #[cfg(not(windows))]
    {
        assert_eq!(game.sample(platform::now(), true, &table, &[]), None);
        std::thread::sleep(Duration::from_millis(3));
        view.poll_now(&ctx, session);
    }
    // Following the layout alone must never request a raw key bitmap.
    assert!(view.follow && !view.highlight);
    let layout_only = game.sample(platform::now(), true, &table, &[1]).unwrap();
    assert_eq!(layout_only, Keys::default());
    game.publish("car", std::iter::empty(), Mode::default(), layout_only);
    assert_eq!(view.poll_now(&ctx, session), Some("car"));
    assert!(!view.pressed("Z") && !view.pressed("Mouse1"));
    view.highlight = true;
    view.poll_now(&ctx, session);
    // The raw game table can mirror a navigation key onto its numpad twin.
    let mut raw = [0; 256];
    raw[0x68] = 128;
    let keys = game.sample(platform::now(), true, &raw, &[0x26]).unwrap();
    game.publish("foot", std::iter::empty(), Mode::default(), keys);
    view.poll_now(&ctx, session);
    assert!(view.pressed("Up") && !view.pressed("Num8"));
    let keys = game
        .sample(platform::now(), true, &raw, &[0x26, 0x68])
        .unwrap();
    game.publish("foot", std::iter::empty(), Mode::default(), keys);
    view.poll_now(&ctx, session);
    assert!(view.pressed("Up") && view.pressed("Num8"));
    for &state in wire::STATES {
        assert!(crate::editor::model::state(state).is_some());
    }
    for (base, layer, aim, wheel, id) in [
        ("foot", "", false, false, "foot"),
        ("foot", "melee", true, false, "aim"),
        ("vehicle", "", false, false, "car"),
        ("car", "", false, false, "car"),
        ("motorbike", "", false, false, "motorbike"),
        ("bicycle", "", false, false, "bicycle"),
        ("boat", "", false, false, "boat"),
        ("passenger", "", false, false, "passenger"),
        ("heli", "", false, false, "heli"),
        ("plane", "", false, false, "plane"),
        ("menu", "map", false, false, "map"),
        ("foot", "", false, true, "wheel"),
        ("car", "radio", false, false, "radio"),
        ("foot", "melee", false, false, "melee"),
        ("foot", "pool_ball", false, false, "pool_ball"),
        ("foot", "pool_cue", false, false, "pool_cue"),
        ("foot", "talk", false, false, "talk"),
        ("foot", "radio_tabs", false, false, "radio_tabs"),
        ("menu", "", false, false, "menu"),
        ("menu", "photo", false, false, "photo"),
        ("foot", "minigame", false, false, "lockpick"),
    ] {
        let keys = game
            .sample(platform::now(), true, &table, &[1, 256])
            .unwrap();
        game.publish(
            base,
            [layer].into_iter(),
            Mode {
                aim,
                wheel,
                ..Mode::default()
            },
            keys,
        );
        assert_eq!(view.poll_now(&ctx, session), Some(id));
        assert!(view.pressed("Z") && view.pressed("Mouse1") && view.pressed("WheelUp"));
        assert!(!view.pressed("W") && !view.pressed("WheelDown"));
    }
    let layers = ["radio", "radio_tabs", "radio_episodes"];
    game.publish("boat", layers.into_iter(), Mode::default(), Keys::default());
    assert_eq!(view.poll_now(&ctx, session), Some("radio_episodes"));
    assert_eq!(view.base_for("radio_episodes"), Some("boat"));
    assert_eq!(view.base_for("radio"), None);
    assert!(!view.pressed("Z"));
    view.highlight = false;
    view.poll_now(&ctx, session);
    assert!(!view.pressed("Z"));
    assert_eq!(
        game.sample(platform::now(), true, &table, &[1, 256]),
        Some(Keys::default())
    );
    view.highlight = true;
    view.poll_now(&ctx, session);
    view.follow = false;
    // The next request must have a distinct timestamp even on a fast machine.
    std::thread::sleep(Duration::from_millis(3));
    view.poll_now(&ctx, session);
    let keys = game.sample(platform::now(), true, &table, &[]).unwrap();
    game.publish("foot", std::iter::empty(), Mode::default(), keys);
    assert_eq!(view.poll_now(&ctx, session), None);
    assert!(view.pressed("Z"));
    assert!(game.sample(platform::now(), false, &table, &[]).is_none());
    view.poll_now(&ctx, session);
    assert!(!view.connected() && !view.pressed("Z"));
    // After losing focus the next poll still lands within the lifetime
    // of a single tap. Previous keys do not leak into the new snapshot.
    assert!(view.next <= Instant::now() + Duration::from_millis(50));
    view.follow = true;
    let keys = game
        .sample(platform::now(), true, &[0; 256], &[0x41])
        .unwrap();
    game.publish(
        "foot",
        std::iter::empty(),
        Mode {
            lockpick: true,
            ..Mode::default()
        },
        keys,
    );
    assert_eq!(view.poll_now(&ctx, session), Some("lockpick"));
    assert!(view.pressed("A") && !view.pressed("Z"));
    view.follow = false;
    view.highlight = false;
    let frame = view.channel.as_ref().unwrap().frame();
    frame.request(1, false);
    let previous = frame.requested();
    assert_eq!(view.poll_now(&ctx, session), None);
    assert!(!view.connected() && view.available());
    assert_eq!(view.channel.as_ref().unwrap().frame().requested(), previous);
    view.highlight = true;

    // Clear a previous session immediately, even between scheduled repaints.
    view.snapshot = Some(wire::Snapshot {
        layout: "car",
        base: "car",
        keys: [2, 0, 0, 0, 0],
    });
    view.next = Instant::now() + Duration::from_secs(1);
    assert!(view.pressed("Mouse1"));
    view.poll(&ctx, None);
    assert!(!view.connected() && !view.pressed("Mouse1"));
    assert!(view.channel.is_none());
    #[cfg(not(windows))]
    assert!(!platform::path(wire::folder_id(folder.encode_utf16())).exists());
    std::fs::write(
        &status,
        format!(
            "{} ../../bogus\n{} 0000000000000000\n",
            wire::LINUX_KEY,
            wire::WINDOWS_KEY
        ),
    )
    .unwrap();
    assert!(game::presence(&dir).live().is_none());
    std::fs::remove_file(status).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn a_disabled_view_does_not_request_updates_when_attaching() {
    let folder = format!("disabled-{}", std::process::id());
    let session = Some(wire::folder_id(folder.encode_utf16()));
    let _game = Publisher::new(&folder.encode_utf16().collect::<Vec<_>>());
    let mut view = Live {
        follow: false,
        highlight: false,
        ..Live::default()
    };
    let ctx = egui::Context::default();
    assert_eq!(view.poll(&ctx, session), None);
    assert_eq!(view.channel.as_ref().unwrap().frame().requested(), 0);
    view.follow = true;
    view.poll(&ctx, session);
    assert_eq!(
        view.channel
            .as_ref()
            .unwrap()
            .frame()
            .interest(platform::now),
        Interest::Layout
    );
}

#[cfg(not(windows))]
#[test]
fn publisher_reconnects_after_a_stalled_linux_editor() {
    let folder = format!("reconnect-{}", std::process::id());
    let id = wire::folder_id(folder.encode_utf16());
    let mut game = Publisher::new(&folder.encode_utf16().collect::<Vec<_>>());
    let old = Channel::open(id).unwrap();
    old.frame().request(1, true);
    let sample = |game: &mut Publisher, now| game.sample(now, true, &[0; 256], &[1]);
    assert_eq!(sample(&mut game, 1), None);
    old.frame().request(2, true);
    assert_ne!(sample(&mut game, 2).unwrap(), Keys::default());
    assert_eq!(sample(&mut game, 752), None);
    drop(old);
    let editor = Channel::open(id).unwrap();
    editor.frame().request(50, true);
    assert_eq!(sample(&mut game, 800), None);
    // The old editor explicitly closed its page. The replacement need
    // not wait through another timeout before sending its first input.
    editor.frame().request(51, true);
    let keys = sample(&mut game, 801).unwrap();
    game.publish("heli", std::iter::empty(), Mode::default(), keys);
    let snapshot = editor.frame().read(52, true).unwrap();
    assert_eq!(snapshot.layout, "heli");
    assert_eq!(snapshot.keys[0], 2);
}

#[cfg(windows)]
#[test]
fn windows_readers_share_layout_without_cancelling_highlights() {
    let folder: Vec<_> = format!("two-editors-{}", std::process::id())
        .encode_utf16()
        .collect();
    let session = Some(wire::folder_id(folder.iter().copied()));
    let mut game = Publisher::new(&folder);
    let ctx = egui::Context::default();
    let mut first = Live {
        highlight: true,
        ..Live::default()
    };
    let mut second = Live::default();
    let publish = |game: &mut Publisher| {
        let keys = game.sample(platform::now(), true, &[0; 256], &[1]).unwrap();
        game.publish("car", std::iter::empty(), Mode::default(), keys);
        keys
    };

    // The layout-only window polls last on every frame.
    first.poll_now(&ctx, session);
    second.poll_now(&ctx, session);
    for _ in 0..3 {
        assert_ne!(publish(&mut game), Keys::default());
        assert_eq!(first.poll_now(&ctx, session), Some("car"));
        assert_eq!(second.poll_now(&ctx, session), Some("car"));
        assert!(first.pressed("Mouse1"));
        assert_eq!(second.snapshot.as_ref().unwrap().keys, Keys::default());
    }

    // Either editor can stop highlighting without cancelling the other.
    second.highlight = true;
    second.poll_now(&ctx, session);
    first.highlight = false;
    first.poll_now(&ctx, session);
    assert_ne!(publish(&mut game), Keys::default());
    second.poll_now(&ctx, session);
    assert!(second.pressed("Mouse1"));
    drop(second);
    assert_eq!(publish(&mut game), Keys::default());
    assert_eq!(first.poll_now(&ctx, session), Some("car"));
}

#[cfg(windows)]
#[test]
fn windows_readers_expire_and_reclaim_highlights_independently() {
    let id = wire::folder_id(format!("reclaim-{}", std::process::id()).encode_utf16());
    let page = Channel::create(id).unwrap();
    let mut sleeping = Channel::open(id).unwrap();
    let mut active = Channel::open(id).unwrap();
    let mut layout = Channel::open(id).unwrap();
    let expiry = 100 + wire::EXPIRE_MS;
    sleeping.request(100, true);
    layout.request(expiry - 1, false);
    assert_eq!(page.frame().interest(|| expiry - 1), Interest::Highlights);
    assert_eq!(page.frame().interest(|| expiry), Interest::Layout);

    active.request(expiry, true);
    drop(sleeping);
    assert_eq!(page.frame().interest(|| expiry), Interest::Highlights);
    active.request(expiry + 1, false);
    assert_eq!(page.frame().interest(|| expiry + 1), Interest::Layout);
    assert_eq!(
        page.frame().interest(|| expiry + 1 + wire::EXPIRE_MS),
        Interest::Idle
    );
}

#[test]
fn expiry_and_folder_isolation() {
    let frame = wire::Frame::default();
    assert_eq!(frame.interest(|| panic!("idle clock read")), Interest::Idle);
    frame.request(100, true);
    assert_eq!(frame.interest(|| 120), Interest::Highlights);
    assert_eq!(frame.interest(|| 850), Interest::Idle);
    frame.request(200, false);
    assert_eq!(frame.interest(|| 201), Interest::Layout);
    let mut stale = Keys::default();
    stale[0] = 1;
    frame.write(100, 0, 0, stale);
    assert_eq!(frame.read(101, false).unwrap().keys, Keys::default());
    assert!(frame.read(849, true).is_some());
    assert!(frame.read(850, true).is_none());
    frame.write(100, usize::MAX, 0, Keys::default());
    assert!(frame.read(101, true).is_none());
    let id = |s: &str| wire::folder_id(s.encode_utf16());
    assert_eq!(id("C:/Game/"), id("c:\\game"));
    assert_ne!(id("C:/Game"), id("C:/Other"));
}

#[test]
fn equal_timestamps_never_mix_layout_and_key_words() {
    let frame = wire::Frame::default();
    frame.write(100, 0, 1, [1; 5]);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..50_000 {
                frame.write(100, 1, 0, [2; 5]);
                frame.write(100, 0, 1, [1; 5]);
            }
        });
        for _ in 0..50_000 {
            if let Some(s) = frame.read(100, true) {
                match (s.layout, s.base) {
                    ("foot", "aim") => assert_eq!(s.keys, [1; 5]),
                    ("aim", "foot") => assert_eq!(s.keys, [2; 5]),
                    mixed => panic!("inconsistent snapshot {mixed:?}"),
                }
            }
        }
    });
}

/// Exercise process boundaries, including distinct monotonic clock origins on Linux.
#[test]
fn live_between_processes() {
    const CHILD: &str = "TRUEKEYS_TEST_DISPLAY_DIR";
    if let Ok(folder) = std::env::var(CHILD) {
        let mut game = Publisher::new(&folder.encode_utf16().collect::<Vec<_>>());
        let mut table = [0; 256];
        table[0x51] = 128;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(6) {
            if let Some(keys) = game.sample(
                50000 + start.elapsed().as_millis() as u64,
                true,
                &table,
                &[2, 257],
            ) {
                game.publish("heli", std::iter::empty(), Mode::default(), keys);
                if keys != Keys::default() {
                    std::thread::sleep(Duration::from_millis(200));
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("No editor requested highlights");
    }
    let folder = std::env::temp_dir().join(format!("truekeys-ipc-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.to_str().unwrap();
    let status = write_status(&folder, wire::folder_id(path.encode_utf16()));
    let session = game::presence(&folder).live();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "ui::live::tests::live_between_processes"])
        .env(CHILD, path)
        .spawn()
        .unwrap();
    let mut view = Live {
        highlight: true,
        ..Live::default()
    };
    let ctx = egui::Context::default();
    let mut verified = false;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(7) {
        if view.poll(&ctx, session) == Some("heli")
            && view.pressed("Q")
            && view.pressed("Mouse2")
            && view.pressed("WheelDown")
        {
            verified = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let result = child.wait().unwrap();
    view.poll(&ctx, None);
    std::fs::remove_file(status).unwrap();
    std::fs::remove_dir(folder).unwrap();
    assert!(verified && result.success());
}

/// Drive the actual Bindings tab with a test publisher, without a game or a window.
#[test]
fn bindings_screen_tracks_layout_and_highlights() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("truekeys-screen-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let folder = dir.to_str().unwrap();
    let id = wire::folder_id(folder.encode_utf16());
    write_status(&dir, id);
    let ctx = egui::Context::default();
    #[cfg(windows)]
    ctx.set_fonts(crate::fonts::system().unwrap());
    let mut shared = test_shared(&ctx, &dir);
    shared.settings.game_folder = folder.into();
    let mut tab = BindingsTab::new();
    let mut game = Publisher::new(&folder.encode_utf16().collect::<Vec<_>>());
    // A running game alone must not request input while there is no
    // keyboard to display. Loading the file should start following it.
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        shared.tick(ctx);
        tab.ui(ctx, &mut shared);
    });
    assert_eq!(shared.presence().live(), Some(id));
    #[cfg(windows)]
    assert!(game
        .sample(platform::now(), true, &[0; 256], &[1])
        .is_none());
    #[cfg(not(windows))]
    assert!(!platform::path(id).exists());
    fs::write(dir.join("truekeys.ini"), crate::editor::default_ini()).unwrap();
    shared.ini_generation += 1;
    let mut opted_in = false;
    for (base, layer, expected, held) in [
        ("foot", "", "foot", &["W"][..]),
        ("car", "", "car", &["W", "A"]),
        ("heli", "", "heli", &["Mouse1"]),
        ("foot", "", "lockpick", &["A"]),
        ("boat", "radio", "radio", &["WheelUp"]),
        ("passenger", "talk", "talk", &["G"]),
        ("menu", "map", "map", &["WheelDown"]),
        ("foot", "", "foot", &[]),
    ] {
        let title = crate::editor::model::state(expected).unwrap().label;
        let codes: Vec<_> = held
            .iter()
            .map(|key| codes::key_code(key).unwrap())
            .collect();
        let until = Instant::now() + Duration::from_secs(4);
        loop {
            // The Linux editor creates its channel on the first UI frame.
            if let Some(keys) = game.sample(platform::now(), true, &[0; 256], &codes) {
                game.publish(
                    base,
                    [layer].into_iter(),
                    Mode {
                        lockpick: expected == "lockpick",
                        ..Mode::default()
                    },
                    keys,
                );
            }
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1920.0, 1080.0),
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                shared.tick(ctx);
                tab.ui(ctx, &mut shared);
            });
            let title_visible = output.shapes.iter().any(|s| {
                matches!(&s.shape,
                    egui::Shape::Text(t) if t.galley.text() == title &&
                    t.galley.job.sections.iter().any(|s| s.format.font_id.size == 22.0)
                )
            });
            let lit: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.fill == egui::Color32::from_rgb(15, 102, 98) => {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .collect();
            let center = |label: &str| {
                output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
            };
            if !opted_in && title_visible {
                assert!(lit.is_empty(), "unrequested keys lit up");
                let Some(pos) = center("Highlight keys") else {
                    assert!(Instant::now() < until, "highlight switch missing");
                    continue;
                };
                for pressed in [true, false] {
                    let mut input = egui::RawInput::default();
                    input.events.push(egui::Event::PointerMoved(pos));
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                    let _ = ctx.run(input, |ctx| tab.ui(ctx, &mut shared));
                }
                opted_in = true;
            } else if title_visible && lit.len() == held.len() {
                // Switch diagrams while W is held. The highlight must follow its
                // logical label, even when the same board and live frame are reused.
                if held == ["W"] {
                    let w = center("W").expect("W cap");
                    let comma = center(",").expect("comma cap");
                    assert!(lit[0].contains(w) && !lit[0].contains(comma));
                    assert_eq!(w.y > comma.y, shared.settings.dvorak_diagram);
                    if !shared.settings.dvorak_diagram {
                        shared.settings.dvorak_diagram = true;
                        continue;
                    }
                    shared.settings.dvorak_diagram = false;
                }
                break;
            }
            assert!(
                Instant::now() < until,
                "{title} visible={title_visible}, lit={lit:?}, held={held:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    drop(tab);
    fs::remove_dir_all(dir).unwrap();
}
