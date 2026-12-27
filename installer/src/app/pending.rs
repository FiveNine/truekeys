//! The live document and its waiting native edit belong to one installation.
//! Keep the folder, expected live contents and draft together in the same file.
//! Older untagged pending.ini files can only be opened for review, never auto-applied.

use super::{engine::{self, Outcome, Request}, files};
use crate::{hash, i18n::tr};
use std::{fs, io, path::{Path, PathBuf}};

const HEADER_LIMIT: usize = 4096;
const TAG: &str = "# truekeys pending v1\t";

pub struct Pending {
    pub label: String,
    pub text: String,
    pub base: String,
}

impl Pending {
    pub fn matches(&self, live: &str) -> bool {
        hash::bytes(live.as_bytes()).is_ok_and(|digest| digest == self.base)
    }
}

fn read(path: &Path) -> io::Result<Option<String>> {
    match files::read_checked_limit(path, files::MAX_BYTES + HEADER_LIMIT) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn legacy(dir: &Path) -> Option<String> {
    files::read_checked(&engine::pending_path(dir)).ok()
        .filter(|s| !s.starts_with(TAG) && !s.trim().is_empty())
}

struct Slot {
    path: PathBuf,
    folder: String,
    before: Option<String>,
}

impl Slot {
    fn find(dir: &Path, game: &Path) -> io::Result<Self> {
        let folder = hash::bytes(game.canonicalize()?.as_os_str().as_encoded_bytes())?;
        // Keep the first slot at pending.ini. A second installation keeps its
        // own slot even after the first one is cleared.
        let other = dir.join(format!("pending-{folder}.ini"));
        if let Some(text) = read(&other)? {
            return Ok(Self { path: other, folder, before: Some(text) });
        }
        let first = engine::pending_path(dir);
        let before = read(&first)?;
        if before.as_deref().is_some_and(|s| !s.starts_with(&format!("{TAG}{folder}\t"))) {
            return Ok(Self { path: other, folder, before: None });
        }
        Ok(Self { path: first, folder, before })
    }

    fn entry(&self) -> io::Result<Option<Pending>> {
        let Some(raw) = &self.before else { return Ok(None) };
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, tr("The waiting bindings are damaged or belong to another folder."));
        let (header, text) = raw.split_once('\n').ok_or_else(invalid)?;
        let mut fields = header.strip_prefix(TAG).ok_or_else(invalid)?.splitn(4, '\t');
        let owner = fields.next().ok_or_else(invalid)?;
        let base = fields.next().ok_or_else(invalid)?;
        let digest = fields.next().ok_or_else(invalid)?;
        let label = fields.next().ok_or_else(invalid)?;
        if raw.len() - text.len() > HEADER_LIMIT || text.len() > files::MAX_BYTES || text.trim().is_empty()
            || owner != self.folder || base.len() != 64 || !base.bytes().all(|b| b.is_ascii_hexdigit())
            || hash::bytes(text.as_bytes())? != digest
        {
            return Err(invalid());
        }
        Ok(Some(Pending { label: label.into(), text: text.into(), base: base.into() }))
    }

    // Another editor can update the draft while this one waits for a
    // live reload or for Windows to release the destination file.
    fn unchanged(&self) -> io::Result<()> {
        if read(&self.path)? != self.before {
            return Err(io::Error::other(tr("The waiting bindings changed outside the app.")));
        }
        Ok(())
    }

    fn update(&self, out: &Outcome) -> io::Result<()> {
        if out.staged.is_none() && self.before.is_none() {
            return Ok(());
        }
        let Some(text) = out.staged.as_ref() else {
            self.unchanged()?;
            return fs::remove_file(&self.path);
        };
        let (_, live) = out.written.as_ref().expect("a successful live save has a base");
        let base = hash::bytes(live.as_bytes())?;
        let digest = hash::bytes(text.as_bytes())?;
        let label = out.label.replace(['\r', '\n'], " ");
        let data = format!("{TAG}{}\t{base}\t{digest}\t{label}\n{text}", self.folder);
        if data.len() - text.len() > HEADER_LIMIT {
            return Err(io::Error::new(io::ErrorKind::InvalidData, tr("The waiting bindings are damaged or belong to another folder.")));
        }
        fs::create_dir_all(self.path.parent().unwrap())?;
        if self.before.is_some() {
            return files::atomic_write_if(&self.path, data.as_bytes(), || self.unchanged());
        }
        // Two instances may both have seen an empty first slot. Only one can claim it.
        use io::Write;
        let mut file = fs::File::create_new(&self.path)?;
        let result = file.write_all(data.as_bytes()).and_then(|()| file.sync_all());
        drop(file);
        result.inspect_err(|_| { let _ = fs::remove_file(&self.path); })
    }
}

pub fn current(dir: &Path, game: &Path) -> io::Result<Option<Pending>> {
    Slot::find(dir, game)?.entry()
}

/// Only report a successful save once the waiting part is on disk too.
pub fn apply(dir: &Path, req: &Request, previous: Option<&str>) -> Outcome {
    let failed = |e: io::Error| tr_format!("Couldn't save the waiting bindings ({e}).", e = e);
    let load = || {
        let slot = Slot::find(dir, &req.folder)?;
        let before = slot.entry()?;
        let matches = match &req.expected {
            Some(base) => before.is_some_and(|p| &p.base == base && p.text == req.text),
            None => before.as_ref().map(|p| p.text.as_str()) == previous,
        };
        if !matches {
            return Err(io::Error::other(tr("The waiting bindings changed outside the app.")));
        }
        Ok(slot)
    };
    let slot = match load() {
        Ok(slot) => slot,
        Err(e) => return Outcome { label: req.label.clone(), error: Some(failed(e)), ..Default::default() },
    };
    let mut out = engine::apply_if(req, || slot.unchanged());
    if out.error.is_none() && !out.rolled_back {
        if let Err(e) = slot.update(&out) {
            out.error = Some(failed(e));
        }
    }
    out
}
