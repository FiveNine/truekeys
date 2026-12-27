/// Field 22 in Linux /proc/PID/stat is the process start tick. The name in
/// parentheses can contain spaces, right parentheses and non-UTF-8 bytes.
pub fn start_tick(stat: &[u8]) -> Option<u64> {
    let end = stat.iter().rposition(|b| *b == b')')?;
    let tail = &stat[end + 1..];
    let mut fields = tail
        .split(|b| b.is_ascii_whitespace())
        .filter(|s| !s.is_empty());
    match fields.next()? {
        b"Z" | b"X" | b"x" => None,
        _ => core::str::from_utf8(fields.nth(18)?).ok()?.parse().ok(),
    }
}

#[cfg(test)]
#[test]
fn parses_start_time_and_rejects_dead_processes() {
    let stat = b"123 (name ) \xff) S 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 9876 23";
    assert_eq!(start_tick(stat), Some(9876));
    assert_eq!(start_tick(b"123 (incomplete) S 4"), None);
    assert_eq!(
        start_tick(b"123 (dead) Z 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22"),
        None
    );
}
