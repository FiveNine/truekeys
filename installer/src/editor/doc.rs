//! truekeys.ini as an editable document that never loses a byte.
//!
//! A document is a list of lines, each kept exactly as read (its text and its own line ending).
//! Only the lines an edit touches are rebuilt; comments, order, spacing, line endings, a missing
//! final newline and a BOM stay as they were, so parse followed by [`Doc::text`] gives back the
//! same bytes.
//!
//! Ported from ClearW0lf's truekeys editor (GPL-3.0-or-later, used here under GPL-3.0). The syntax
//! follows `crates/controls/src/config.rs`: `#` starts a comment anywhere, words split on spaces
//! and commas.

/// A whole file.
#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    pub lines: Vec<Line>,
    /// The line ending most lines use (new lines get it).
    pub eol: &'static str,
}

/// One line: its text, its line ending ("" for a last line without one) and what it means.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub raw: String,
    pub eol: String,
    pub info: Info,
}

/// What a line means.
#[derive(Clone, Debug, PartialEq)]
pub enum Info {
    Blank,
    /// The trimmed comment, `#` included.
    Comment(String),
    /// `[name]` or `[name : parent]`; `parent` is what follows the colon, trimmed.
    Section { name: String, parent: Option<String>, comment: String },
    Bind(Bind),
    /// A line the game would skip (no `=`).
    Other(String),
}

/// `  Key  =  value   # comment`, split so it can be rebuilt with its own spacing.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Bind {
    pub indent: String,
    pub key: String,
    pub pad_key: String,
    pub pad_eq: String,
    pub value: String,
    pub pad_tail: String,
    pub comment: String,
    pub words: Vec<String>,
}

/// Which parent a section names.
#[derive(Clone, Debug, PartialEq)]
pub enum Parent {
    /// No colon: [common] (or nothing, for [common] itself).
    Default,
    /// `[name : -]` or `[name :]`: no parent.
    None,
    Named(String),
}

/// A section's place in the document: the header line, and the lines after it up to the next
/// header (`start..end`).
#[derive(Clone, Debug, PartialEq)]
pub struct SectionRange {
    pub name: String,
    pub parent: Parent,
    pub header: usize,
    pub start: usize,
    pub end: usize,
}

/// The game splits a value on whitespace and commas.
pub fn split_words(value: &str) -> Vec<String> {
    value.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Splits text into (text, line ending) pairs without losing a character.
fn split_lines(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let b = text.as_bytes();
    let (mut i, n) = (0, b.len());
    while i < n {
        let mut j = i;
        while j < n && b[j] != b'\n' && b[j] != b'\r' {
            j += 1;
        }
        let eol = if j >= n {
            ""
        } else if b[j] == b'\r' && j + 1 < n && b[j + 1] == b'\n' {
            "\r\n"
        } else if b[j] == b'\r' {
            "\r"
        } else {
            "\n"
        };
        out.push((text[i..j].to_string(), eol.to_string()));
        i = j + eol.len();
    }
    out
}

/// The leading whitespace of `s` and the rest.
fn split_lead(s: &str) -> (&str, &str) {
    let rest = s.trim_start();
    (&s[..s.len() - rest.len()], rest)
}

/// `s` without its trailing whitespace, and that whitespace.
fn split_trail(s: &str) -> (&str, &str) {
    let body = s.trim_end();
    (body, &s[body.len()..])
}

/// What a raw line means.
pub fn classify(raw: &str) -> Info {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Info::Blank;
    }
    if trimmed.starts_with('#') {
        return Info::Comment(trimmed.to_string());
    }
    if let Some(s) = section(text) {
        return s;
    }
    if let Some(b) = bind(text) {
        return Info::Bind(b);
    }
    Info::Other(trimmed.to_string())
}

/// `[inner]` with only whitespace or a comment after it.
fn section(text: &str) -> Option<Info> {
    let rest = text.trim_start().strip_prefix('[')?;
    let close = rest.find(']')?;
    let inner = &rest[..close];
    let after = rest[close + 1..].trim_start();
    if !after.is_empty() && !after.starts_with('#') {
        return None;
    }
    let (name, parent) = match inner.split_once(':') {
        Some((a, b)) => (a.trim(), Some(b.trim().to_string())),
        None => (inner.trim(), None),
    };
    Some(Info::Section { name: name.to_string(), parent, comment: after.to_string() })
}

/// `Key = value # comment`: the key can't hold `=` or `#`, the value can't hold `#`.
fn bind(text: &str) -> Option<Bind> {
    let (indent, rest) = split_lead(text);
    let stop = rest.find(['=', '#'])?;
    if stop == 0 || rest.as_bytes()[stop] != b'=' {
        return None;
    }
    let (key, pad_key) = split_trail(&rest[..stop]);
    let (pad_eq, after) = split_lead(&rest[stop + 1..]);
    let (value_part, comment) = match after.find('#') {
        Some(h) => (&after[..h], &after[h..]),
        None => (after, ""),
    };
    let (value, pad_tail) = split_trail(value_part);
    Some(Bind {
        indent: indent.to_string(),
        key: key.to_string(),
        pad_key: pad_key.to_string(),
        pad_eq: pad_eq.to_string(),
        value: value.to_string(),
        pad_tail: pad_tail.to_string(),
        comment: comment.to_string(),
        words: split_words(value),
    })
}

fn make_line(raw: String, eol: String) -> Line {
    let info = classify(&raw);
    Line { raw, eol, info }
}

/// `Key = value`, or `Key =` for nothing.
pub fn format_bind(key: &str, value: &str) -> String {
    if value.is_empty() { format!("{key} =") } else { format!("{key} = {value}") }
}

/// A bind line with a new key and / or value, keeping its spacing and trailing comment.
pub fn rebuild_bind(b: &Bind, key: Option<&str>, value: Option<&str>) -> String {
    let key = key.unwrap_or(&b.key);
    let value = value.unwrap_or(&b.value);
    let was_empty = b.value.is_empty();
    let pad_eq = if b.pad_eq.is_empty() { " " } else { &b.pad_eq };
    let tail = if !b.comment.is_empty() {
        let pad = if value.is_empty() {
            ""
        } else if was_empty {
            "   "
        } else if b.pad_tail.is_empty() {
            "  "
        } else {
            &b.pad_tail
        };
        format!("{pad}{}", b.comment)
    } else if !value.is_empty() && !was_empty {
        b.pad_tail.clone()
    } else {
        String::new()
    };
    // an emptied line is just "Key ="
    let after_eq = if value.is_empty() {
        if b.comment.is_empty() { "" } else if b.pad_eq.is_empty() { " " } else { &b.pad_eq }
    } else {
        pad_eq
    };
    format!("{}{key}{}={after_eq}{value}{tail}", b.indent, b.pad_key)
}

impl Doc {
    pub fn parse(text: &str) -> Doc {
        let lines: Vec<Line> = split_lines(text).into_iter().map(|(r, e)| make_line(r, e)).collect();
        let eol = dominant_eol(&lines);
        Doc { lines, eol }
    }

    /// The file's bytes.
    pub fn text(&self) -> String {
        let mut out = String::with_capacity(self.lines.iter().map(|l| l.raw.len() + 2).sum());
        for l in &self.lines {
            out.push_str(&l.raw);
            out.push_str(&l.eol);
        }
        out
    }

    /// The bind at line `idx`, if it is one.
    pub fn bind_at(&self, idx: usize) -> Option<&Bind> {
        match &self.lines.get(idx)?.info {
            Info::Bind(b) => Some(b),
            _ => None,
        }
    }

    /// Replaces line `idx`'s text (its line ending stays).
    pub fn set_line(&mut self, idx: usize, raw: String) {
        let eol = std::mem::take(&mut self.lines[idx].eol);
        self.lines[idx] = make_line(raw, eol);
    }

    /// Changes the key and / or value of the bind line at `idx`.
    pub fn edit_bind(&mut self, idx: usize, key: Option<&str>, value: Option<&str>) -> Result<(), String> {
        let raw = match self.bind_at(idx) {
            Some(b) => rebuild_bind(b, key, value),
            None => return Err(format!("line {} is not a binding", idx + 1)),
        };
        self.set_line(idx, raw);
        Ok(())
    }

    /// Inserts lines before position `at` (0..=len). A missing final newline stays missing.
    pub fn insert_lines(&mut self, at: usize, raws: &[String]) {
        if raws.is_empty() {
            return;
        }
        let eol = self.eol.to_string();
        let mut added: Vec<Line> = raws.iter().map(|r| make_line(r.clone(), eol.clone())).collect();
        let at = at.min(self.lines.len());
        if at >= self.lines.len() && self.lines.last().is_some_and(|l| l.eol.is_empty()) {
            // appending after a last line without a newline: it gets one, the new last line has none
            self.lines.last_mut().unwrap().eol = eol;
            added.last_mut().unwrap().eol = String::new();
        }
        self.lines.splice(at..at, added);
    }

    /// Removes the lines at `idxs`. A missing final newline stays missing.
    pub fn remove_lines(&mut self, idxs: &[usize]) {
        if idxs.is_empty() {
            return;
        }
        let n = self.lines.len();
        let last_had_none = self.lines.last().is_some_and(|l| l.eol.is_empty());
        let dropped_last = idxs.contains(&(n.wrapping_sub(1)));
        let mut i = 0;
        self.lines.retain(|_| {
            let keep = !idxs.contains(&i);
            i += 1;
            keep
        });
        if dropped_last && last_had_none {
            if let Some(l) = self.lines.last_mut() {
                l.eol.clear();
            }
        }
    }

    /// The sections, in file order (a name may come more than once).
    pub fn sections(&self) -> Vec<SectionRange> {
        let mut out: Vec<SectionRange> = Vec::new();
        for (i, l) in self.lines.iter().enumerate() {
            if let Info::Section { name, parent, .. } = &l.info {
                if let Some(cur) = out.last_mut() {
                    cur.end = i;
                }
                let parent = match parent.as_deref() {
                    None => Parent::Default,
                    Some("-") | Some("") => Parent::None,
                    Some(p) => Parent::Named(p.to_string()),
                };
                out.push(SectionRange { name: name.clone(), parent, header: i, start: i + 1, end: self.lines.len() });
            }
        }
        out
    }
}

fn dominant_eol(lines: &[Line]) -> &'static str {
    let count = |e: &str| lines.iter().filter(|l| l.eol == e).count();
    let (lf, crlf, cr) = (count("\n"), count("\r\n"), count("\r"));
    if lf == 0 && crlf == 0 && cr == 0 {
        return "\n";
    }
    // ties go to the first of \n, \r\n, \r
    if lf >= crlf && lf >= cr {
        "\n"
    } else if crlf >= cr {
        "\r\n"
    } else {
        "\r"
    }
}

/// One line of a diff: ' ' same, '-' only in the first text, '+' only in the second.
#[derive(Clone, Debug, PartialEq)]
pub struct DiffLine {
    pub kind: char,
    pub text: String,
}

/// A line diff (longest common subsequence) of two texts.
pub fn diff_text(a: &str, b: &str) -> Vec<DiffLine> {
    let lines = |t: &str| -> Vec<String> {
        if t.is_empty() {
            return Vec::new();
        }
        split_lines(t).into_iter().map(|(r, _)| r).chain(if t.ends_with(['\n', '\r']) { Some(String::new()) } else { None }).collect()
    };
    let (a, b) = (lines(a), lines(b));
    let (n, m) = (a.len(), b.len());
    let mut dp = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[at(i, j)] = if a[i] == b[j] { dp[at(i + 1, j + 1)] + 1 } else { dp[at(i + 1, j)].max(dp[at(i, j + 1)]) };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(DiffLine { kind: ' ', text: a[i].clone() });
            i += 1;
            j += 1;
        } else if dp[at(i + 1, j)] >= dp[at(i, j + 1)] {
            out.push(DiffLine { kind: '-', text: a[i].clone() });
            i += 1;
        } else {
            out.push(DiffLine { kind: '+', text: b[j].clone() });
            j += 1;
        }
    }
    out.extend(a[i..].iter().map(|t| DiffLine { kind: '-', text: t.clone() }));
    out.extend(b[j..].iter().map(|t| DiffLine { kind: '+', text: t.clone() }));
    out
}

/// The diff as hunks with `ctx` lines of context around each change; empty when the texts match.
pub fn diff_hunks(a: &str, b: &str, ctx: usize) -> Vec<Vec<DiffLine>> {
    let d = diff_text(a, b);
    let mut keep = vec![false; d.len()];
    for (i, x) in d.iter().enumerate() {
        if x.kind != ' ' {
            for k in keep.iter_mut().take((i + ctx + 1).min(d.len())).skip(i.saturating_sub(ctx)) {
                *k = true;
            }
        }
    }
    let mut hunks: Vec<Vec<DiffLine>> = Vec::new();
    let mut open = false;
    for (x, k) in d.into_iter().zip(keep) {
        if k {
            if !open {
                hunks.push(Vec::new());
                open = true;
            }
            hunks.last_mut().unwrap().push(x);
        } else {
            open = false;
        }
    }
    hunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_is_byte_identical() {
        let def = crate::editor::default_ini();
        for text in [
            def.to_string(),
            def.replace('\n', "\r\n"),
            format!("\u{feff}{def}"),
            def.trim_end_matches('\n').to_string(),
            "a = b\r\nc = d\rx\n\n[s : -]  # c\n".to_string(),
            String::new(),
        ] {
            assert_eq!(Doc::parse(&text).text(), text);
        }
    }

    #[test]
    fn lines_mean_what_the_game_reads() {
        assert_eq!(classify("  # hi "), Info::Comment("# hi".into()));
        assert_eq!(classify("[aim : -]  # x"), Info::Section { name: "aim".into(), parent: Some("-".into()), comment: "# x".into() });
        assert_eq!(classify("[foot]"), Info::Section { name: "foot".into(), parent: None, comment: String::new() });
        let Info::Bind(b) = classify("  E =  key:F22 layer:talk   # talk") else { panic!() };
        assert_eq!((b.key.as_str(), b.value.as_str(), b.words.len(), b.comment.as_str()), ("E", "key:F22 layer:talk", 2, "# talk"));
        let Info::Bind(b) = classify("W =") else { panic!() };
        assert!(b.value.is_empty() && b.words.is_empty());
        assert!(matches!(classify("just words"), Info::Other(_)));
        assert!(matches!(classify("# = x"), Info::Comment(_)));
        assert!(matches!(classify("=x"), Info::Other(_)));
    }

    #[test]
    fn edits_keep_spacing_and_comments() {
        let mut d = Doc::parse("[foot]\nW = @LS_UP   # fwd\nS = X");
        d.edit_bind(1, Some("Up"), None).unwrap();
        assert_eq!(d.lines[1].raw, "Up = @LS_UP   # fwd");
        d.edit_bind(1, None, Some("")).unwrap();
        assert_eq!(d.lines[1].raw, "Up = # fwd");
        d.edit_bind(2, None, Some("")).unwrap();
        assert_eq!(d.lines[2].raw, "S =");
        d.insert_lines(3, &["A = B".into()]);
        assert_eq!(d.text(), "[foot]\nUp = # fwd\nS =\nA = B");
        d.remove_lines(&[3]);
        assert_eq!(d.text(), "[foot]\nUp = # fwd\nS =");
        assert_eq!(d.sections()[0].end, 3);
    }

    #[test]
    fn diff_finds_changed_lines() {
        let h = diff_hunks("a\nb\nc\nd\ne\nf\ng\n", "a\nb\nc\nX\ne\nf\ng\n", 1);
        assert_eq!(h.len(), 1);
        let kinds: String = h[0].iter().map(|l| l.kind).collect();
        assert_eq!(kinds, " -+ ");
        assert!(diff_hunks("a\n", "a\n", 2).is_empty());
    }
}
