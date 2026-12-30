use super::{Fingerprint, Span, CACHE_FILES, INDEX_ONLY_FILES};
use chrono::{DateTime, Utc};
use ring::digest::{digest, SHA256};
use std::{
    collections::BTreeMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

// Version the filename when the set of recognized records or timestamps changes.
// Only an opaque path key, a change token and UTC bounds survive process exit.
const NAME: &str = "report-dates-v1.idx";
const MAX_FILES: usize = CACHE_FILES + INDEX_ONLY_FILES;
const MAX_BYTES: u64 = 6 * 1024 * 1024;
type Entries = BTreeMap<String, (u64, Span)>;

pub(super) struct DateIndex {
    pub(super) file: PathBuf,
    entries: Entries,
    dirty: bool,
}

fn key(path: &Path) -> String {
    let hash = digest(&SHA256, path.as_os_str().as_encoded_bytes());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash.as_ref()[..16]);
    format!("{:032x}", u128::from_be_bytes(bytes))
}

fn stamp(fingerprint: &Fingerprint) -> u64 {
    let mut hasher = DefaultHasher::new();
    fingerprint.hash(&mut hasher);
    hasher.finish()
}

fn restore(file: &Path) -> Option<Entries> {
    let mut bytes = Vec::new();
    fs::File::open(file)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let (checksum, payload) = bytes.split_at_checked(SHA256.output_len())?;
    if digest(&SHA256, payload).as_ref() != checksum {
        return None;
    }
    let entries: Entries = serde_json::from_slice(payload).ok()?;
    (entries.len() <= MAX_FILES).then_some(entries)
}

impl DateIndex {
    pub(super) fn open(directory: &Path) -> Self {
        let file = directory.join(NAME);
        Self {
            entries: restore(&file).unwrap_or_default(),
            file,
            dirty: false,
        }
    }

    pub(super) fn excludes(
        &self,
        path: &Path,
        before: &Fingerprint,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> bool {
        self.entries
            .get(&key(path))
            .is_some_and(|(token, span)| *token == stamp(before) && !span.overlaps(&start, &end))
    }

    pub(super) fn remember(&mut self, path: &Path, before: &Fingerprint, span: Span) {
        let entry = (stamp(before), span);
        if self.entries.insert(key(path), entry) != Some(entry) {
            self.dirty = true;
        }
        if self.entries.len() > MAX_FILES {
            self.entries.pop_first();
        }
    }

    pub(super) fn save(&mut self) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let directory = self.file.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(directory)?;
        let payload = serde_json::to_vec(&self.entries)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        file.write_all(digest(&SHA256, &payload).as_ref())?;
        file.write_all(&payload)?;
        file.persist(&self.file)?;
        self.dirty = false;
        Ok(())
    }
}
