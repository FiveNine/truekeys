//! A call on the phone, told from browsing it by what the game reads.
//!
//! The phone shows in both. Browsed, it is a menu: the game reads GAME_MENU_ACCEPT and neither
//! sprint nor attack. In a call the player walks and looks round as without the phone: those are read
//! and the menu's accept isn't. (As a call or an app starts or ends, the game reads nearly
//! everything for a moment.)

const GAME_MENU_ACCEPT: usize = 0x1A9;
/// SPRINT, ATTACK, VEH_ATTACK: none is read while the phone is browsed, on foot or in a vehicle.
const PLAY: [usize; 3] = [0x30, 0x33, 0xA3];

pub fn watches_action(id: usize) -> bool {
    id == GAME_MENU_ACCEPT || PLAY.contains(&id)
}

/// How long the phone shows before the reads tell: as it comes up, the last ones are from before it.
const WATCH_MS: u64 = 400;
/// How many frames back a read counts: to start a call, and to keep one (longer, so that it isn't
/// dropped by a short gap).
const START: u32 = 6;
const KEEP: u32 = 20;

#[derive(Default)]
pub struct PhoneCall {
    shown_ms: Option<u64>,
    on: bool,
    request: Option<u64>,
}

impl PhoneCall {
    // Like JF's PhoneComing, distinguish an explicit opening gesture from
    // an unsolicited call. Only a fresh press of the configured native
    // action can arm this. Never mute the camera on a rejected press.
    pub fn key(&mut self, now: u64, enabled: bool, press: bool, held: bool) {
        if !enabled || held && self.request.is_some_and(|t| now.saturating_sub(t) >= 300) {
            self.request = None;
        } else if press && self.shown_ms.is_none() {
            self.request = Some(now);
        }
    }

    /// Poll once per input tick only while waiting for the game to acknowledge
    /// a bound phone press. Do not grant focus based on a key alone.
    pub fn scan_due(&self, now: u64, regular: u64) -> bool {
        now >= regular
            || self.shown_ms.is_none()
                && self.request.is_some_and(|t| now.saturating_sub(t) < 400)
    }

    pub fn tracking_press(&self) -> bool {
        self.request.is_some()
    }

    pub fn opening(&self, now: u64) -> bool {
        self.request.is_some_and(|t| now.saturating_sub(t) < 1100)
            && self.shown_ms.is_some_and(|t| now.saturating_sub(t) < 700)
    }

    /// One frame: whether the phone shows, and whether the game read an action within so many
    /// frames. Returns whether a call is on.
    pub fn step(&mut self, now: u64, shown: bool, read: impl Fn(usize, u32) -> bool) -> bool {
        if !shown {
            if self.shown_ms.is_some() || self.request.is_some_and(|t| now.saturating_sub(t) >= 400) {
                *self = Self::default();
            }
            return false;
        }
        if self.shown_ms.is_none() && self.request.is_some_and(|t| now.saturating_sub(t) >= 400) {
            self.request = None;
        }
        let since = *self.shown_ms.get_or_insert(now);
        if self.opening(now) {
            return false;
        }
        self.request = None;
        let plays = |frames| PLAY.iter().any(|&id| read(id, frames));
        self.on = if self.on {
            // The game can still read sprint or attack as the phone
            // comes out, especially on a cold open at low native FPS.
            // Recent menu reads with no matching gameplay reads are
            // positive evidence that browsing has taken over. A brief
            // gap or a bulk read of *both* still keeps an actual call.
            plays(KEEP) && (plays(2) || !read(GAME_MENU_ACCEPT, 1))
        } else {
            now.saturating_sub(since) >= WATCH_MS && plays(START) && !read(GAME_MENU_ACCEPT, START)
        };
        self.on
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPRINT: usize = PLAY[0];
    const VEH_ATTACK: usize = PLAY[2];

    fn reads(ids: &'static [usize]) -> impl Fn(usize, u32) -> bool {
        move |id, _| ids.contains(&id)
    }

    fn shown_for_a_while() -> PhoneCall {
        let mut call = PhoneCall::default();
        assert!(!call.step(1000, true, reads(&[GAME_MENU_ACCEPT])));
        call
    }

    #[test]
    fn every_read_it_asks_for_is_watched() {
        PhoneCall { shown_ms: Some(0), ..Default::default() }.step(5000, true, |id, _| {
            assert!(watches_action(id));
            id != GAME_MENU_ACCEPT
        });
    }

    #[test]
    fn a_pending_press_scans_each_tick_without_latching_fast_polling() {
        let mut call = PhoneCall::default();
        assert!(!call.scan_due(109, 160));
        call.key(110, true, true, true);
        call.step(110, false, reads(&[]));
        assert!(call.scan_due(126, 160));
        assert!(!call.opening(126));
        call.step(126, true, reads(&[]));
        assert!(!call.scan_due(130, 176));
        assert!(call.scan_due(176, 176));
        call.step(176, false, reads(&[]));
        call.key(210, true, true, true);
        assert!(!call.scan_due(610, 614));
        call.key(800, true, true, true);
        call.key(817, false, false, false);
        assert!(!call.scan_due(818, 850));
    }

    #[test]
    fn browsing_is_no_call() {
        let mut call = shown_for_a_while();
        assert!(!call.step(5000, true, reads(&[GAME_MENU_ACCEPT])));
        assert!(!call.step(5016, true, |_, _| true), "an app opens: nearly everything at once");
        assert!(!call.step(5032, true, reads(&[])), "an app with nothing to accept");
    }

    #[test]
    fn a_call_is_told_on_foot_and_in_a_vehicle() {
        for play in [&[SPRINT], &[VEH_ATTACK]] {
            let mut call = shown_for_a_while();
            assert!(call.step(5000, true, reads(play)));
            assert!(call.step(5016, true, |_, _| true), "nearly everything at once, in the call");
            assert!(!call.step(5032, true, reads(&[GAME_MENU_ACCEPT])), "back to browsing");
        }
    }

    #[test]
    fn the_opening_animation_cannot_hold_a_browsable_phone_for_twenty_ticks() {
        let mut call = PhoneCall::default();
        assert!(!call.step(100, true, reads(&[SPRINT])));
        // A cold phone still reads movement while the actor raises it.
        call.step(501, true, reads(&[SPRINT]));
        assert!(call.step(551,true,|id,age| id==GAME_MENU_ACCEPT || id==SPRINT && age>=1));
        // Then the UI reads accept on its own for multiple ticks. Old
        // SPRINT activity must not delay the first dot by another second.
        assert!(!call.step(690,true,|id,age| id==GAME_MENU_ACCEPT || id==SPRINT && age>=4));
        assert!(!call.step(715,true,reads(&[GAME_MENU_ACCEPT])));
    }

    #[test]
    fn opening_with_the_bound_phone_key_does_not_surrender_its_first_menu_frame() {
        let mut call=PhoneCall::default();
        assert!(!call.tracking_press());
        call.key(20,true,true,true);
        assert!(call.tracking_press());
        assert!(!call.step(20,false,reads(&[SPRINT])));
        // Native HF1. A gameplay read can remain live past the normal call
        // threshold even though the user asked for a phone, not a call.
        call.key(126,true,false,false);
        assert!(!call.step(126,true,reads(&[SPRINT])));
        assert!(call.opening(126));
        assert!(!call.step(564,true,reads(&[SPRINT])));
        assert!(!call.step(660,true,|_,_|true));
        assert!(!call.step(903,true,reads(&[GAME_MENU_ACCEPT])));
        assert!(!call.opening(903));
        assert!(call.step(1490,true,reads(&[SPRINT])), "a call can still start");
    }

    #[test]
    fn opening_does_not_swallow_a_call_a_failed_request_a_hold_or_a_handoff() {
        for mode in 0..5 {
            let mut call=PhoneCall::default();
            call.key(10,true,mode!=0,true);
            assert!(!call.opening(11), "no visible phone, no camera capture");
            if mode==1 { call.key(360,true,false,true); } // long press
            if mode==2 { call.key(200,false,false,false); } // focus or control changed
            if mode==3 {
                call.step(150,true,reads(&[]));
                call.step(176,false,reads(&[]));
            }
            let shown=if mode==4 {1700} else {400};
            call.step(shown,true,reads(&[SPRINT]));
            assert!(!call.opening(shown), "mode {mode}");
            assert!(call.step(shown+WATCH_MS,true,reads(&[SPRINT])), "mode {mode}");
        }
    }

    #[test]
    fn a_stale_accept_or_a_bulk_read_cannot_end_a_live_call() {
        let mut call = shown_for_a_while();
        assert!(call.step(5000,true, reads(&[VEH_ATTACK])));
        assert!(call.step(5060,true, |_,_| true));
        assert!(call.step(5260,true, |id,age| (id == GAME_MENU_ACCEPT || id==VEH_ATTACK) && age >= 4));
    }

    #[test]
    fn a_short_gap_keeps_the_call() {
        let mut call = shown_for_a_while();
        let read_ago = |ago: u32| move |id: usize, frames: u32| id == SPRINT && ago <= frames;
        assert!(call.step(5000, true, read_ago(0)));
        assert!(call.step(5200, true, read_ago(KEEP)));
        assert!(!call.step(5216, true, read_ago(KEEP + 1)));
        assert!(!call.step(5232, true, read_ago(START + 1)), "a new one needs a fresher read");
    }

    #[test]
    fn reads_from_before_the_phone_do_not_count() {
        let mut call = PhoneCall::default();
        assert!(!call.step(1000, true, reads(&[SPRINT])));
        assert!(!call.step(1000 + WATCH_MS - 1, true, reads(&[SPRINT])));
        assert!(call.step(1000 + WATCH_MS, true, reads(&[SPRINT])));
        assert!(!call.step(2000, false, reads(&[SPRINT])), "put away");
        assert!(!call.step(2016, true, reads(&[SPRINT])), "out again: it starts over");
    }
}
