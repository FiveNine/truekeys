//! BuckMe. JF #148 identified the three money widgets. Only use their
//! identity and geometry. No text, balance, script or account data is read.
//! Only the owner of the current phone UI job calls this code.
use super::{bounds, centre, layers, obj, on_screen, ptr, r32, r64, root, visible, Lock, Plane};

pub(super) const MONEY: u32 = 0xa441_60e8;
const MAX: usize = 400;
type Signature = (usize, usize, usize, usize, u32, u32);
static MISS: Lock<Option<(Signature, u64)>> = Lock::new(None);

/// No negative probing on a launcher, no scan every frame while
/// reading an article. Positives always need fresh evidence.
pub(super) fn shown(base: usize, p: Plane, now: u64, session: u32) -> bool {
    if !ptr(p.root) || !ptr(p.screens) {
        return false;
    }
    let key = (
        p.screens,
        p.layer,
        p.root,
        p.owner.1,
        r32(p.screens + 0x12e4),
        session,
    );
    if MISS
        .lock()
        .is_some_and(|(old, t)| old == key && now >= t && now - t < 250)
    {
        return false;
    }
    let yes = three_fields(base, p);
    *MISS.lock() = (!yes).then_some((key, now));
    yes
}

fn three_fields(base: usize, p: Plane) -> bool {
    // Bound both the number of objects and child links followed, including
    // a malformed cycle. Do not dereference UI data from an earlier job.
    if !obj(base, p.root) || !visible(p.root) {
        return false;
    }
    let mut work = alloc::vec![p.root];
    let mut fields = [[0f32; 2]; 3];
    let mut n = 0;
    let mut visits = 0;
    while let Some(parent) = work.pop() {
        if r32(parent + 0x16c) > 64 {
            return false;
        }
        for widget in layers(parent) {
            visits += 1;
            if visits > MAX {
                return false;
            }
            // Header reads use checked copies. Walk parent-linked handles
            // cheaply. Validate the full visible chain only on a name hit.
            if widget == p.root || r64(widget + 0x70) != parent {
                continue;
            }
            if r32(widget + 0x134) == MONEY {
                if root(base, widget) != Some(p.root) {
                    continue;
                }
                if n == 3 || !on_screen(p.screens, widget) {
                    return false;
                }
                let Some(at) = bounds(base, widget).map(centre) else {
                    return false;
                };
                if !(0.0..p.size[0]).contains(&at[0])
                    || !(0.0..p.size[1]).contains(&at[1])
                    || fields[..n].contains(&at)
                {
                    return false;
                }
                fields[n] = at;
                n += 1;
            }
            work.push(widget);
        }
    }
    n == 3
}
