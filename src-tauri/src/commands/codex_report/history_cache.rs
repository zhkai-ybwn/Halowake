use super::*;
mod date_index;
use date_index::DateIndex;
use std::{
    borrow::Cow,
    collections::BTreeMap,
    sync::{Arc, Mutex, OnceLock},
    time::SystemTime,
};

const CACHE_BYTES: usize = 64 * 1024 * 1024;
const FILE_BYTES: usize = 4 * 1024 * 1024;
// Small rollouts can share the existing byte budget. An evicted body leaves
// only its fingerprint and time span, never a second copy of the messages.
const CACHE_FILES: usize = 16_384;
const INDEX_ONLY_FILES: usize = 16_384;

#[derive(Clone, PartialEq, Hash)]
struct Fingerprint {
    len: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
    #[cfg(windows)]
    changed: i64,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

// A sync tool can restore the original mtime after an equal-length rewrite.
// Stable Rust does not expose Windows ChangeTime through MetadataExt.
#[cfg(windows)]
fn metadata_and_change_time(path: &Path) -> Option<(fs::Metadata, i64)> {
    use std::os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, RawHandle},
    };
    #[repr(C)]
    #[derive(Default)]
    struct FileBasicInfo {
        creation_time: i64,
        last_access_time: i64,
        last_write_time: i64,
        change_time: i64,
        attributes: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandleEx(
            handle: RawHandle,
            class: i32,
            info: *mut FileBasicInfo,
            size: u32,
        ) -> i32;
    }
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_BASIC_INFO: i32 = 0;
    let file = fs::File::options()
        .access_mode(FILE_READ_ATTRIBUTES)
        .open(path)
        .ok()?;
    let mut info = FileBasicInfo::default();
    // SAFETY: the handle stays open and the output buffer has the Win32
    // FILE_BASIC_INFO layout and size required by the FileBasicInfo class.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FILE_BASIC_INFO,
            &mut info,
            std::mem::size_of::<FileBasicInfo>() as u32,
        )
    };
    if ok == 0 || info.change_time == 0 {
        return None;
    }
    Some((file.metadata().ok()?, info.change_time))
}

fn fingerprint(path: &Path) -> Option<Fingerprint> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    #[cfg(windows)]
    let (meta, changed) = metadata_and_change_time(path)?;
    #[cfg(not(windows))]
    let meta = fs::metadata(path).ok()?;
    Some(Fingerprint {
        len: meta.len(),
        modified: meta.modified().ok()?,
        created: meta.created().ok(),
        #[cfg(windows)]
        changed,
        #[cfg(unix)]
        identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
    })
}

// Include both timestamp conventions to cover Codex, Claude and Antigravity.
// A span can admit false positives. The provider still filters each message.
#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Debug)]
struct Span(Option<(DateTime<Utc>, DateTime<Utc>)>);

impl Span {
    fn record(&mut self, entry: &Value) {
        for key in ["timestamp", "created_at"] {
            let Some(value) = entry.get(key).and_then(Value::as_str) else {
                continue;
            };
            let Ok(time) = DateTime::parse_from_rfc3339(value) else {
                continue;
            };
            let time = time.with_timezone(&Utc);
            let (first, last) = self.0.get_or_insert((time, time));
            *first = (*first).min(time);
            *last = (*last).max(time);
        }
    }

    fn overlaps(&self, from: &DateTime<Utc>, to: &DateTime<Utc>) -> bool {
        self.0
            .is_some_and(|(first, last)| last >= *from && first <= *to)
    }
}

struct Cached {
    fingerprint: Fingerprint,
    span: Span,
    entries: Option<Arc<Vec<Value>>>,
    oversized: bool,
    weight: usize,
    used: u64,
}

#[derive(Default)]
struct Cache {
    files: HashMap<Arc<Path>, Cached>,
    dates: Option<DateIndex>,
    // Each file appears in exactly one queue. Never scan all cached paths to evict one.
    bodies: BTreeMap<u64, Arc<Path>>,
    index_only: BTreeMap<u64, Arc<Path>>,
    bytes: usize,
    tick: u64,
}

impl Cache {
    fn remove(&mut self, path: &Path) {
        if let Some(old) = self.files.remove(path) {
            self.bytes -= old.weight;
            self.bodies.remove(&old.used);
            self.index_only.remove(&old.used);
        }
    }

    fn insert(&mut self, path: &Path, mut file: Cached) {
        self.remove(path);
        if let Some(index) = &mut self.dates {
            index.remember(path, &file.fingerprint, file.span);
        }
        self.tick += 1;
        file.used = self.tick;
        self.bytes += file.weight;
        let path = Arc::<Path>::from(path);
        if file.entries.is_some() {
            self.bodies.insert(self.tick, path.clone());
        } else {
            self.index_only.insert(self.tick, path.clone());
        }
        self.files.insert(path, file);
        while self.bytes > CACHE_BYTES || self.bodies.len() > CACHE_FILES {
            let Some((used, path)) = self.bodies.pop_first() else {
                break;
            };
            if let Some(old) = self.files.get_mut(&path) {
                old.entries = None;
                self.bytes -= std::mem::take(&mut old.weight);
                self.index_only.insert(used, path);
            }
        }
        while self.index_only.len() > INDEX_ONLY_FILES {
            if let Some((_, path)) = self.index_only.pop_first() {
                self.files.remove(&path);
            }
        }
    }
}

static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
// Same-file misses share a gate. Different files may still read in parallel.
static GATES: OnceLock<[Mutex<()>; 16]> = OnceLock::new();

// The desktop command supplies its own clearable cache directory. Tests and
// callers without one still get the same results with only the in-memory cache.
pub(super) fn with_date_index<T>(directory: &Path, query: impl FnOnce() -> T) -> T {
    let cache = CACHE.get_or_init(|| Mutex::new(Cache::default()));
    if let Ok(mut cache) = cache.lock() {
        cache
            .dates
            .get_or_insert_with(|| DateIndex::open(directory));
    }
    let result = query();
    if let Ok(mut cache) = cache.lock() {
        if let Some(index) = &mut cache.dates {
            let _ = index.save();
        }
    }
    result
}

pub(super) enum HistoryRecords {
    Cached(Arc<Vec<Value>>),
    Streaming(Box<dyn Iterator<Item = Value>>),
}
impl HistoryRecords {
    pub(super) fn iter(&mut self) -> Box<dyn Iterator<Item = Cow<'_, Value>> + '_> {
        match self {
            Self::Cached(entries) => Box::new(entries.iter().map(Cow::Borrowed)),
            Self::Streaming(records) => Box::new(records.map(Cow::Owned)),
        }
    }
}

fn parse_record(line: &str) -> Option<Value> {
    // Compile the same case-sensitive byte patterns once for all sources.
    static TAGS: OnceLock<[memchr::memmem::Finder<'static>; 7]> = OnceLock::new();
    let tags = TAGS.get_or_init(|| {
        [
            "\"session_meta\"",
            "\"user\"",
            "\"assistant\"",
            "\"user_message\"",
            "\"agent_message\"",
            "\"USER_INPUT\"",
            "\"PLANNER_RESPONSE\"",
        ]
        .map(memchr::memmem::Finder::new)
    });
    if !tags.iter().any(|tag| tag.find(line.as_bytes()).is_some()) {
        return None;
    }
    serde_json::from_str(line).ok()
}

// A single open reader serves both the cacheable prefix and any oversized tail.
// Only a clean EOF proves that we have seen every date in a file.
struct RecordReader {
    reader: Box<dyn BufRead>,
    line: String,
    complete: bool,
}

impl RecordReader {
    fn open(path: &Path) -> Option<Self> {
        Some(Self {
            reader: history_reader(path)?,
            line: String::new(),
            complete: false,
        })
    }
}

impl Iterator for RecordReader {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        loop {
            self.line.clear();
            match self.reader.read_line(&mut self.line) {
                Ok(0) => {
                    self.complete = true;
                    return None;
                }
                Err(_) => return None,
                Ok(_) => {
                    if let Some(entry) = parse_record(&self.line) {
                        return Some(entry);
                    }
                }
            }
        }
    }
}

// Metadata consumers may stop after a handful of records. Never build or
// displace a whole-file snapshot for an unbounded prefix read.
pub(super) fn records(path: &Path) -> Option<HistoryRecords> {
    Some(HistoryRecords::Streaming(Box::new(
        RecordReader::open(path)?.fuse(),
    )))
}

pub(super) fn records_in_range(path: &Path, from: &str, to: &str) -> Option<HistoryRecords> {
    let start = DateTime::parse_from_rfc3339(from).ok()?.with_timezone(&Utc);
    let end = DateTime::parse_from_rfc3339(to).ok()?.with_timezone(&Utc);
    read(path, start, end)
}

fn read(path: &Path, start: DateTime<Utc>, end: DateTime<Utc>) -> Option<HistoryRecords> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    let gates = GATES.get_or_init(|| std::array::from_fn(|_| Mutex::new(())));
    let _gate = gates[hasher.finish() as usize % gates.len()].lock().ok()?;
    let cache = CACHE.get_or_init(|| Mutex::new(Cache::default()));
    let Some(before) = fingerprint(path) else {
        cache.lock().ok()?.remove(path);
        // Filesystems without reliable metadata must still return readable history.
        return records(path);
    };
    {
        let mut cache = cache.lock().ok()?;
        if let Some(found) = cache
            .files
            .get(path)
            .filter(|entry| entry.fingerprint == before)
        {
            if !found.span.overlaps(&start, &end) {
                return None;
            }
            if let Some(entries) = &found.entries {
                let entries = Arc::clone(entries);
                let used = found.used;
                if let Some(key) = cache.bodies.remove(&used) {
                    cache.tick += 1;
                    let tick = cache.tick;
                    cache.files.get_mut(path)?.used = tick;
                    cache.bodies.insert(tick, key);
                }
                return Some(HistoryRecords::Cached(entries));
            }
            // An evicted small snapshot can be promoted again on a hit.
            // A genuinely oversized file can only be streamed.
            if found.oversized {
                drop(cache);
                return records(path);
            }
        }
        cache.remove(path);
        if cache
            .dates
            .as_ref()
            .is_some_and(|index| index.excludes(path, &before, start, end))
        {
            return None;
        }
    }
    let mut entries = Vec::new();
    let mut span = Span::default();
    let mut weight = 0;
    let mut reader = RecordReader::open(path)?;
    while let Some(record) = reader.next() {
        // Conservatively account for JSON allocation overhead, not just source bytes.
        weight += reader.line.len().saturating_mul(4) + 128;
        span.record(&record);
        entries.push(record);
        if weight > FILE_BYTES {
            let path = path.to_path_buf();
            let tail = std::iter::from_fn(move || {
                if let Some(entry) = reader.next() {
                    span.record(&entry);
                    return Some(entry);
                }
                if reader.complete && fingerprint(&path).as_ref() == Some(&before) {
                    if let Ok(mut cache) = cache.lock() {
                        cache.insert(
                            &path,
                            Cached {
                                fingerprint: before.clone(),
                                span,
                                entries: None,
                                oversized: true,
                                weight: 0,
                                used: 0,
                            },
                        );
                    }
                }
                None
            });
            return Some(HistoryRecords::Streaming(Box::new(
                entries.into_iter().chain(tail.fuse()),
            )));
        }
    }
    if !reader.complete {
        return Some(HistoryRecords::Streaming(Box::new(entries.into_iter())));
    }
    let entries = Arc::new(entries);
    if fingerprint(path).as_ref() == Some(&before) {
        cache.lock().ok()?.insert(
            path,
            Cached {
                fingerprint: before,
                span,
                entries: Some(Arc::clone(&entries)),
                oversized: false,
                weight,
                used: 0,
            },
        );
    }
    Some(HistoryRecords::Cached(entries))
}

#[cfg(test)]
mod tests {
    use super::*;
    const POINT: &str = "2026-07-01T00:00:00Z";
    const ROW: &str =
        "{\"type\":\"user\",\"timestamp\":\"2026-07-01T00:00:00Z\",\"message\":\"one\"}\n";

    fn snapshot(path: &Path) -> Option<HistoryRecords> {
        records_in_range(path, POINT, POINT)
    }

    #[test]
    fn metadata_prefix_does_not_fill_the_message_cache() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("metadata.jsonl");
        fs::write(&path, ROW.repeat(50)).unwrap();
        assert_eq!(records(&path).unwrap().iter().take(1).count(), 1);
        assert!(!CACHE.get().is_some_and(|cache| cache
            .lock()
            .unwrap()
            .files
            .contains_key(path.as_path())));
    }

    #[test]
    fn restart_index_contains_only_validated_dates_and_opaque_identifiers() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("private-project.jsonl");
        fs::write(&path, ROW.replace("one", "private-message-sentinel")).unwrap();
        let before = fingerprint(&path).unwrap();
        let mut span = Span::default();
        span.record(&serde_json::json!({"timestamp":POINT}));
        let day = DateTime::parse_from_rfc3339(POINT)
            .unwrap()
            .with_timezone(&Utc);
        let tomorrow = day + chrono::Duration::days(1);
        let dir = temp.path().join("cache");
        let mut index = DateIndex::open(&dir);
        index.remember(&path, &before, span);
        index.save().unwrap();
        let bytes = fs::read(&index.file).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        for private in ["private-project", "private-message-sentinel"] {
            assert!(!text.contains(private));
        }
        let restored = DateIndex::open(&dir);
        assert!(restored.excludes(&path, &before, tomorrow, tomorrow));
        assert!(!restored.excludes(&path, &before, day, day));
        assert!(!restored.excludes(&temp.path().join("new.jsonl"), &before, tomorrow, tomorrow));
        fs::write(&path, ROW.repeat(2)).unwrap();
        assert!(!restored.excludes(&path, &fingerprint(&path).unwrap(), tomorrow, tomorrow));
        let mut corrupt = bytes;
        corrupt[0] ^= 1;
        fs::write(&index.file, corrupt).unwrap();
        assert!(!DateIndex::open(&dir).excludes(&path, &before, tomorrow, tomorrow));
    }

    #[test]
    fn unrelated_dates_do_not_touch_an_unchanged_history_body() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("past.jsonl");
        fs::write(&path, concat!(
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"past\"}}\n",
            "{\"type\":\"event_msg\",\"timestamp\":\"2026-07-01T00:00:00+08:00\",\"payload\":{\"type\":\"user_message\",\"message\":\"before\"}}\n",
        )).unwrap();
        let june = ("2026-06-30T00:00:00Z", "2026-06-30T23:59:59.999Z");
        let july = ("2026-07-01T00:00:00Z", "2026-07-01T23:59:59.999Z");
        assert!(parse_codex_session(&path, june.0, june.1).is_some());
        let last_use = || CACHE.get().unwrap().lock().unwrap().files[path.as_path()].used;
        let first = last_use();
        assert!(parse_codex_session(&path, july.0, july.1).is_none());
        assert_eq!(
            last_use(),
            first,
            "a date miss should consult only the time index"
        );
        assert!(parse_codex_session(&path, june.0, june.1).is_some());
        assert!(last_use() > first);
    }

    #[test]
    fn eviction_keeps_only_the_time_span_and_correctly_accounts_for_replacements() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("small.jsonl");
        fs::write(&path, "test").unwrap();
        let fingerprint = fingerprint(&path).unwrap();
        let make = |weight| {
            let mut span = Span::default();
            span.record(&serde_json::json!({"created_at":"2026-07-01T03:00:00+03:00"}));
            Cached {
                fingerprint: fingerprint.clone(),
                span,
                entries: Some(Arc::new(vec![Value::Null])),
                oversized: false,
                weight,
                used: 0,
            }
        };
        let mut cache = Cache::default();
        let first = make(FILE_BYTES);
        let weak = Arc::downgrade(first.entries.as_ref().unwrap());
        cache.insert(&path, first);
        for i in 0..CACHE_BYTES / FILE_BYTES {
            cache.insert(Path::new(&i.to_string()), make(FILE_BYTES));
        }
        assert_eq!(cache.bytes, CACHE_BYTES);
        assert!(weak.upgrade().is_none());
        let old = &cache.files[path.as_path()];
        assert!(old.entries.is_none());
        let point = "2026-07-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        assert!(old.span.overlaps(&point, &point));
        assert!(!old.span.overlaps(
            &(point + chrono::Duration::nanoseconds(1)),
            &(point + chrono::Duration::days(1))
        ));
        cache.insert(&path, make(1));
        cache.insert(&path, make(2));
        assert_eq!(cache.bytes, CACHE_BYTES - FILE_BYTES + 2);
        assert_eq!(
            cache.files.len(),
            cache.index_only.len() + cache.bodies.len()
        );
        cache.remove(&path);
        assert_eq!(cache.bytes, CACHE_BYTES - FILE_BYTES);
        assert_eq!(cache.index_only.len(), 1);
    }

    #[test]
    fn small_file_cache_remains_bounded_when_switching_beyond_4096_files() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let fingerprint = fingerprint(file.path()).unwrap();
        let mut cache = Cache::default();
        for i in 0..(CACHE_FILES + INDEX_ONLY_FILES + 1) {
            cache.insert(
                Path::new(&i.to_string()),
                Cached {
                    fingerprint: fingerprint.clone(),
                    span: Span::default(),
                    entries: Some(Arc::new(Vec::new())),
                    oversized: false,
                    weight: 512,
                    used: 0,
                },
            );
            if i == 9_999 {
                assert_eq!(cache.bodies.len(), 10_000);
                assert!(cache.files[Path::new("0")].entries.is_some());
            }
        }
        assert_eq!(cache.bodies.len(), CACHE_FILES);
        assert_eq!(cache.index_only.len(), INDEX_ONLY_FILES);
        assert_eq!(cache.bytes, CACHE_FILES * 512);
        assert!(!cache.files.contains_key(Path::new("0")));
    }

    #[test]
    fn read_errors_keep_the_usable_prefix_without_caching_it() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("partial.jsonl");
        fs::write(&path, b"{\"type\":\"user\"}\n\xff\n").unwrap();
        assert!(matches!(
            snapshot(&path),
            Some(HistoryRecords::Streaming(_))
        ));
        assert_eq!(snapshot(&path).unwrap().iter().count(), 1);
        assert!(!CACHE
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .files
            .contains_key(path.as_path()));
    }

    #[test]
    fn oversized_files_stream_without_retaining_their_records() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("large.jsonl");
        let record =
            serde_json::json!({"type":"user", "text":"x".repeat(FILE_BYTES / 4)}).to_string();
        fs::write(&path, record).unwrap();
        assert!(matches!(
            snapshot(&path),
            Some(HistoryRecords::Streaming(_))
        ));
        assert_eq!(snapshot(&path).unwrap().iter().count(), 1);
        assert!(CACHE
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .files
            .get(path.as_path())
            .unwrap()
            .entries
            .is_none());
    }

    #[test]
    fn oversized_history_keeps_date_bounds_only_after_a_complete_stable_scan() {
        let temp = tempfile::tempdir().unwrap();
        let june = "2026-06-30T23:59:59Z";
        let july = "2026-07-01T00:00:00Z";
        let other = "2026-07-02T00:00:00Z";
        let head = format!(
            "{{\"timestamp\":\"{july}\",\"type\":\"user\",\"text\":\"{}\"}}\n",
            "x".repeat(FILE_BYTES / 4)
        );
        let tail = format!("{{\"created_at\":\"{june}\",\"type\":\"USER_INPUT\"}}\n");
        for name in ["history.jsonl", "archive.jsonl.zst"] {
            let path = temp.path().join(name);
            let write = |text: &str| {
                if name.ends_with(".zst") {
                    fs::write(&path, zstd::stream::encode_all(text.as_bytes(), 1).unwrap())
                        .unwrap();
                } else {
                    fs::write(&path, text).unwrap();
                }
            };
            write(&format!("{head}{tail}"));
            let read = |date| records_in_range(&path, date, date);
            assert!(read(july).unwrap().iter().next().is_some());
            // An abandoned iterator hasn't seen the out-of-order continuation yet.
            assert_eq!(read(june).unwrap().iter().count(), 2);
            assert!(read(other).is_none());
            {
                let cache = CACHE.get().unwrap().lock().unwrap();
                let file = &cache.files[path.as_path()];
                assert!(file.entries.is_none());
                assert_eq!(file.weight, 0);
                assert!(cache.index_only.contains_key(&file.used));
            }
            write(&format!(
                "{head}{tail}{{\"type\":\"assistant\",\"timestamp\":\"{other}\"}}\n"
            ));
            assert_eq!(read(other).unwrap().iter().count(), 3);
        }
    }

    #[test]
    #[ignore = "synthetic performance benchmark"]
    fn benchmark_large_history_date_switch() {
        let temp = tempfile::tempdir().unwrap();
        let mut files = Vec::new();
        for i in 0..24 {
            let day = i % 12 + 1;
            let mut content = String::new();
            for (key, kind) in [("timestamp", "user"), ("created_at", "USER_INPUT")] {
                let message = format!("{{\"{key}\":\"2026-07-{day:02}T12:00:00Z\",\"type\":\"{kind}\",\"content\":\"{}\"}}\n", "x".repeat(10_000));
                let noise = format!(
                    "{{\"type\":\"tool\",\"payload\":\"{}\"}}\n",
                    "y".repeat(10_000)
                );
                content.push_str(&(message + &noise).repeat(60));
            }
            let path = if i < 12 {
                let path = temp.path().join(format!("{i}.jsonl"));
                fs::write(&path, content).unwrap();
                path
            } else {
                let path = temp.path().join(format!("{i}.jsonl.zst"));
                fs::write(
                    &path,
                    zstd::stream::encode_all(content.as_bytes(), 1).unwrap(),
                )
                .unwrap();
                path
            };
            files.push(path);
        }
        for day in [1, 2, 31, 1] {
            let time = format!("2026-07-{day:02}T12:00:00Z");
            let start = std::time::Instant::now();
            let mut hits = 0;
            let mut scanned = 0;
            for file in &files {
                if let Some(mut rows) = records_in_range(file, &time, &time) {
                    scanned += 1;
                    for row in rows.iter() {
                        if row
                            .get("timestamp")
                            .or_else(|| row.get("created_at"))
                            .and_then(Value::as_str)
                            == Some(&time)
                        {
                            hits += 1;
                        }
                    }
                }
            }
            assert_eq!(hits, if day == 31 { 0 } else { 240 });
            println!(
                "day={day} scanned={scanned} hits={hits} elapsed={:?}",
                start.elapsed()
            );
        }
    }

    #[test]
    fn reuses_unchanged_records_and_invalidates_append_truncate_delete() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("history.jsonl");
        let line = ROW;
        fs::write(&path, line).unwrap();
        let HistoryRecords::Cached(a) = snapshot(&path).unwrap() else {
            panic!()
        };
        let HistoryRecords::Cached(b) = snapshot(&path).unwrap() else {
            panic!()
        };
        assert!(Arc::ptr_eq(&a, &b));
        fs::write(&path, format!("{line}{line}")).unwrap();
        assert_eq!(snapshot(&path).unwrap().iter().count(), 2);
        fs::write(&path, "").unwrap();
        assert_eq!(snapshot(&path).unwrap().iter().count(), 0);
        fs::remove_file(&path).unwrap();
        assert!(snapshot(&path).is_none());
        fs::write(&path, line).unwrap();
        assert_eq!(snapshot(&path).unwrap().iter().count(), 1);
    }
    #[test]
    fn simultaneous_readers_share_one_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("history.jsonl");
        fs::write(&path, ROW).unwrap();
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        let HistoryRecords::Cached(entries) = snapshot(&path).unwrap() else {
                            panic!()
                        };
                        entries
                    })
                })
                .collect();
            let snapshots: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
            assert!(snapshots
                .iter()
                .all(|entries| Arc::ptr_eq(entries, &snapshots[0])));
        });
    }
}
