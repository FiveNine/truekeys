//! A source list put on other keys while the game runs (a [native] key changed in mid-game).

use alloc::vec::Vec;

/// `entries` ({source, second source, flags} each) on other keys: the first of `sources` in the
/// first entry and so on, the last of them in the rest. As many entries as before, each with its
/// own flags: the game sized the mapping's state by them.
pub fn rekeyed(entries: &[[u32; 3]], sources: &[u16]) -> Vec<[u32; 3]> {
    let Some(&last) = sources.last() else { return entries.to_vec() };
    entries.iter().enumerate().map(|(i, e)| [u32::from(sources.get(i).copied().unwrap_or(last)), e[1], e[2]]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rekeyed_list_keeps_its_length_and_flags() {
        let list = [[0x14, 0xF000, 0x100], [0x14, 0xF000, 0x201]];
        assert_eq!(rekeyed(&list, &[0x05]), [[0x05, 0xF000, 0x100], [0x05, 0xF000, 0x201]]);
        // A combo's partner goes to every entry after the first.
        assert_eq!(rekeyed(&[[1, 0xF000, 7]; 3], &[0x05, 0x7F]), [[0x05, 0xF000, 7], [0x7F, 0xF000, 7], [0x7F, 0xF000, 7]]);
        // The halves of an axis keep their sign.
        assert_eq!(rekeyed(&[[0x41, 0xF000, 1], [0x44, 0xF000, 0]], &[0x51, 0x45]), [[0x51, 0xF000, 1], [0x45, 0xF000, 0]]);
        assert_eq!(rekeyed(&list, &[]), list);
    }
}
