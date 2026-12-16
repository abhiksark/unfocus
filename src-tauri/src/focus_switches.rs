//! Local-only, observe-only tracker for OS-level app and window focus switches.
//!
//! Compares opaque OS window/process IDs in memory to count focus transitions.
//! Never reads, logs, or persists window titles, application names, URLs, or
//! keystrokes. Storage or probe failures never stop the reminder scheduler.

use crate::{
    activity::AFK_THRESHOLD_SECONDS,
    authorize_main_caller,
    probes::FocusTarget,
    storage_recovery::{
        create_new_file_with_permissions, existing_file_permissions, quarantine_invalid_hard_link,
        replace_file_atomically, LoadFailure, LocalSnapshot, StorageDiagnostic,
        StorageFailureCategory, StorageLoadHealth,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{State, WebviewWindow};

const STORAGE_FILE_NAME: &str = "focus-switches.json";
const STORAGE_SCHEMA_VERSION: u32 = 1;
const MILLIS_PER_SECOND: u64 = 1_000;
const DAY_SECONDS: u64 = 24 * 60 * 60;
const WEEK_SECONDS: u64 = 7 * DAY_SECONDS;
/// Keep at least ninety days of focus-switch buckets, matching activity and
/// break-ledger retention.
const RETENTION_SECONDS: u64 = 90 * DAY_SECONDS;
const RETENTION_MS: u64 = RETENTION_SECONDS * MILLIS_PER_SECOND;
/// 15-minute buckets align with every timezone offset (including :30 and :45)
/// as well as History hourly/daily boundaries while capping 90-day storage to
/// at most 8,640 entries.
pub(crate) const BUCKET_MS: u64 = 15 * 60 * MILLIS_PER_SECOND;
/// A wall-clock jump larger than 60 seconds (e.g. suspend/resume) breaks
/// continuity so the next sample establishes a fresh baseline.
const MAX_CONTINUITY_GAP_MS: u64 = 60 * MILLIS_PER_SECOND;
/// Throttle disk flushes to at most once every 30 seconds.
const WRITE_THROTTLE_MS: u64 = 30 * MILLIS_PER_SECOND;
const MAX_RANGE_BUCKETS: usize = 1_024;

static TEMP_FILE_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedBucket {
    start_ms: u64,
    count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedFocusSwitches {
    version: u32,
    buckets: Vec<PersistedBucket>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FocusSwitchSummary {
    pub(crate) window_label: String,
    pub(crate) window_seconds: u64,
    pub(crate) last_day_switches: u64,
    pub(crate) last_week_switches: u64,
    pub(crate) probe_available: bool,
}

#[derive(Debug, Clone, Default)]
struct FocusSwitchTracker {
    buckets: BTreeMap<u64, u32>,
    last_target: Option<u64>,
    last_observed_ms: Option<u64>,
    probe_available: bool,
    last_persisted_ms: Option<u64>,
    dirty: bool,
}

impl FocusSwitchTracker {
    fn from_buckets(buckets: BTreeMap<u64, u32>, now_ms: u64) -> Self {
        let mut tracker = Self {
            buckets,
            last_target: None,
            last_observed_ms: None,
            probe_available: false,
            last_persisted_ms: Some(now_ms),
            dirty: false,
        };
        tracker.prune(now_ms);
        tracker
    }

    fn bucket_start(at_ms: u64) -> u64 {
        (at_ms / BUCKET_MS) * BUCKET_MS
    }

    fn prune(&mut self, now_ms: u64) {
        let cutoff = Self::bucket_start(now_ms.saturating_sub(RETENTION_MS));
        self.buckets
            .retain(|&start_ms, &mut count| start_ms >= cutoff && count > 0);
    }

    /// Observe one scheduler sample. Returns `true` when a new switch was
    /// recorded and the bucket map is dirty.
    fn observe(
        &mut self,
        now_ms: u64,
        focus: Option<Option<FocusTarget>>,
        idle_seconds: Option<u64>,
    ) -> bool {
        let Some(target_opt) = focus else {
            self.probe_available = false;
            self.last_target = None;
            self.last_observed_ms = Some(now_ms);
            return false;
        };

        self.probe_available = true;
        if let Some(prev_ms) = self.last_observed_ms {
            if now_ms < prev_ms || now_ms.saturating_sub(prev_ms) > MAX_CONTINUITY_GAP_MS {
                self.last_target = None;
            }
        }
        self.last_observed_ms = Some(now_ms);

        if idle_seconds.is_some_and(|secs| secs >= AFK_THRESHOLD_SECONDS) {
            self.last_target = None;
            return false;
        }

        let Some(target) = target_opt else {
            return false;
        };
        if target.is_unfocus {
            return false;
        }

        let switched = match self.last_target {
            Some(prev_id) if prev_id != target.id => {
                let key = Self::bucket_start(now_ms);
                let entry = self.buckets.entry(key).or_insert(0);
                *entry = entry.saturating_add(1);
                self.prune(now_ms);
                self.dirty = true;
                true
            }
            _ => false,
        };
        self.last_target = Some(target.id);
        switched
    }

    fn should_flush(&self, now_ms: u64) -> bool {
        if !self.dirty {
            return false;
        }
        match self.last_persisted_ms {
            Some(last) => now_ms.saturating_sub(last) >= WRITE_THROTTLE_MS,
            None => true,
        }
    }

    fn snapshot_buckets(&self) -> Vec<PersistedBucket> {
        self.buckets
            .iter()
            .filter(|(_, &count)| count > 0)
            .map(|(&start_ms, &count)| PersistedBucket { start_ms, count })
            .collect()
    }

    fn summary(&self, now_ms: u64) -> FocusSwitchSummary {
        let day_start = now_ms.saturating_sub(DAY_SECONDS * MILLIS_PER_SECOND);
        let week_start = now_ms.saturating_sub(WEEK_SECONDS * MILLIS_PER_SECOND);

        let mut last_day_switches: u64 = 0;
        let mut last_week_switches: u64 = 0;
        for (&bucket_start, &count) in &self.buckets {
            if bucket_start > now_ms {
                continue;
            }
            let bucket_end = bucket_start.saturating_add(BUCKET_MS);
            if bucket_end > week_start {
                last_week_switches = last_week_switches.saturating_add(u64::from(count));
            }
            if bucket_end > day_start {
                last_day_switches = last_day_switches.saturating_add(u64::from(count));
            }
        }

        FocusSwitchSummary {
            window_label: "Last 24 hours".to_owned(),
            window_seconds: DAY_SECONDS,
            last_day_switches,
            last_week_switches,
            probe_available: self.probe_available,
        }
    }

    fn range_counts(&self, boundaries: &[u64], now_ms: u64) -> Result<Vec<u64>, String> {
        validate_boundaries(boundaries, now_ms)?;
        let mut counts = Vec::with_capacity(boundaries.len() - 1);
        for window in boundaries.windows(2) {
            let start = window[0];
            let end = window[1];
            let sum: u64 = self
                .buckets
                .range(start..end)
                .map(|(_, &count)| u64::from(count))
                .sum();
            counts.push(sum);
        }
        Ok(counts)
    }
}

fn validate_boundaries(boundaries: &[u64], now_ms: u64) -> Result<(), String> {
    if boundaries.len() < 2 {
        return Err("focus switch range requires at least two boundaries".into());
    }
    let bucket_count = boundaries.len() - 1;
    if bucket_count > MAX_RANGE_BUCKETS {
        return Err(format!(
            "focus switch range may request at most {MAX_RANGE_BUCKETS} buckets"
        ));
    }
    for pair in boundaries.windows(2) {
        if pair[0] >= pair[1] {
            return Err("focus switch range boundaries must be strictly increasing".into());
        }
    }
    let first = boundaries[0];
    let last = boundaries[boundaries.len() - 1];
    let max_span_ms = RETENTION_MS.saturating_add(2 * DAY_SECONDS * MILLIS_PER_SECOND);
    if last.saturating_sub(first) > max_span_ms {
        return Err("focus switch range exceeds retained history span".into());
    }
    let earliest_allowed = now_ms.saturating_sub(max_span_ms);
    if first < earliest_allowed && last < earliest_allowed {
        // Still allow querying older dates within retention window cleanly as zeros.
    }
    Ok(())
}

#[derive(Debug)]
enum PersistenceMessage {
    Flush(Vec<PersistedBucket>),
    Shutdown,
}

#[derive(Debug)]
struct PersistenceWorker {
    sender: mpsc::Sender<PersistenceMessage>,
    join: Option<thread::JoinHandle<()>>,
}

impl Drop for PersistenceWorker {
    fn drop(&mut self) {
        let _ = self.sender.send(PersistenceMessage::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[derive(Debug)]
struct FocusSwitchRuntime {
    tracker: FocusSwitchTracker,
    persistence: Arc<PersistenceWorker>,
}

#[derive(Debug)]
enum FocusSwitchStorageState {
    Available(FocusSwitchRuntime),
    Unavailable(LoadFailure),
}

#[derive(Debug, Clone)]
pub(crate) struct FocusSwitchHandle {
    inner: Arc<Mutex<FocusSwitchStorageState>>,
    path: Arc<PathBuf>,
    recovery: Arc<Mutex<()>>,
}

impl FocusSwitchHandle {
    pub(crate) fn initialize(config_dir: &Path) -> Self {
        Self::initialize_at(config_dir, epoch_ms(SystemTime::now()))
    }

    fn initialize_at(config_dir: &Path, now_ms: u64) -> Self {
        let path = config_dir.join(STORAGE_FILE_NAME);
        let state = match load_runtime(&path, now_ms) {
            Ok(runtime) => FocusSwitchStorageState::Available(runtime),
            Err(failure) => FocusSwitchStorageState::Unavailable(failure),
        };
        Self {
            inner: Arc::new(Mutex::new(state)),
            path: Arc::new(path),
            recovery: Arc::new(Mutex::new(())),
        }
    }

    pub(crate) fn observe(
        &self,
        now_ms: u64,
        focus: Option<Option<FocusTarget>>,
        idle_seconds: Option<u64>,
    ) {
        let Ok(mut storage) = self.inner.lock() else {
            return;
        };
        let FocusSwitchStorageState::Available(runtime) = &mut *storage else {
            return;
        };
        let _ = runtime.tracker.observe(now_ms, focus, idle_seconds);
        if runtime.tracker.should_flush(now_ms) {
            let snapshot = runtime.tracker.snapshot_buckets();
            runtime.tracker.dirty = false;
            runtime.tracker.last_persisted_ms = Some(now_ms);
            let queued = runtime
                .persistence
                .sender
                .send(PersistenceMessage::Flush(snapshot))
                .is_ok();
            drop(storage);
            if !queued {
                eprintln!("could not queue focus-switch snapshot for persistence");
            }
        }
    }

    pub(crate) fn snapshot(&self, now_ms: u64) -> LocalSnapshot<FocusSwitchSummary> {
        let Ok(storage) = self.inner.lock() else {
            return LocalSnapshot::unavailable(StorageFailureCategory::Read);
        };
        match &*storage {
            FocusSwitchStorageState::Available(runtime) => {
                LocalSnapshot::available(runtime.tracker.summary(now_ms))
            }
            FocusSwitchStorageState::Unavailable(failure) => {
                LocalSnapshot::unavailable(failure.category)
            }
        }
    }

    pub(crate) fn range_counts(&self, boundaries: &[u64], now_ms: u64) -> Result<Vec<u64>, String> {
        let storage = self
            .inner
            .lock()
            .map_err(|_| "focus switch tracker lock is poisoned".to_owned())?;
        match &*storage {
            FocusSwitchStorageState::Available(runtime) => {
                runtime.tracker.range_counts(boundaries, now_ms)
            }
            FocusSwitchStorageState::Unavailable(failure) => Err(failure.technical_error.clone()),
        }
    }

    pub(crate) fn diagnostics(&self) -> StorageDiagnostic {
        let Ok(storage) = self.inner.lock() else {
            return LoadFailure::read("focus switch state lock is poisoned").diagnostic();
        };
        match &*storage {
            FocusSwitchStorageState::Available(_) => StorageDiagnostic::available(),
            FocusSwitchStorageState::Unavailable(failure) => failure.diagnostic(),
        }
    }

    pub(crate) fn retry_load(&self, now_ms: u64) -> StorageLoadHealth {
        let Ok(_recovery) = self.recovery.lock() else {
            return StorageLoadHealth::unavailable(StorageFailureCategory::Read);
        };
        if self.is_available() {
            return StorageLoadHealth::available();
        }
        match load_runtime(&self.path, now_ms) {
            Ok(runtime) => {
                if let Ok(mut storage) = self.inner.lock() {
                    *storage = FocusSwitchStorageState::Available(runtime);
                }
                StorageLoadHealth::available()
            }
            Err(failure) => {
                let category = failure.category;
                if let Ok(mut storage) = self.inner.lock() {
                    *storage = FocusSwitchStorageState::Unavailable(failure);
                }
                StorageLoadHealth::unavailable(category)
            }
        }
    }

    pub(crate) fn start_new(&self, now_ms: u64) -> Result<StorageLoadHealth, String> {
        let _recovery = self
            .recovery
            .lock()
            .map_err(|_| "focus switch recovery lock is poisoned".to_owned())?;
        if self.is_available() {
            return Ok(StorageLoadHealth::available());
        }
        {
            let storage = self
                .inner
                .lock()
                .map_err(|_| "focus switch state lock is poisoned".to_owned())?;
            match &*storage {
                FocusSwitchStorageState::Available(_) => return Ok(StorageLoadHealth::available()),
                FocusSwitchStorageState::Unavailable(failure) => {
                    if failure.category != StorageFailureCategory::Invalid {
                        return Err(
                            "focus switch history can only be reset when the file is invalid"
                                .into(),
                        );
                    }
                }
            }
        }

        let current_bytes = fs::read(&*self.path)
            .map_err(|error| format!("could not read focus-switch file for reset: {error}"))?;
        if parse_buckets(&current_bytes).is_ok() {
            return Ok(self.retry_load(now_ms));
        }

        let _ = quarantine_invalid_hard_link(&self.path, &current_bytes)
            .map_err(|error| format!("could not quarantine invalid focus-switch file: {error}"))?;
        let runtime = start_persistence_worker(
            self.path.as_ref().clone(),
            FocusSwitchTracker::from_buckets(BTreeMap::new(), now_ms),
        )
        .map_err(|error| format!("could not start focus-switch persistence worker: {error}"))?;
        if let Err(error) = write_buckets_atomically(&self.path, &[]) {
            return Err(format!("could not initialize focus-switch file: {error}"));
        }
        if let Ok(mut storage) = self.inner.lock() {
            *storage = FocusSwitchStorageState::Available(runtime);
        }
        Ok(StorageLoadHealth::available())
    }

    fn is_available(&self) -> bool {
        self.inner
            .lock()
            .is_ok_and(|storage| matches!(*storage, FocusSwitchStorageState::Available(_)))
    }
}

fn load_runtime(path: &Path, now_ms: u64) -> Result<FocusSwitchRuntime, LoadFailure> {
    let buckets = match fs::read(path) {
        Ok(bytes) => parse_buckets(&bytes).map_err(LoadFailure::invalid)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
        Err(error) => {
            return Err(LoadFailure::read(format!(
                "could not read {}: {error}",
                path.display()
            )));
        }
    };
    let tracker = FocusSwitchTracker::from_buckets(buckets, now_ms);
    start_persistence_worker(path.to_path_buf(), tracker)
        .map_err(|error| LoadFailure::read(format!("could not start focus-switch worker: {error}")))
}

fn parse_buckets(bytes: &[u8]) -> Result<BTreeMap<u64, u32>, String> {
    let parsed: PersistedFocusSwitches = serde_json::from_slice(bytes)
        .map_err(|error| format!("invalid focus-switch history JSON: {error}"))?;
    if parsed.version != STORAGE_SCHEMA_VERSION {
        return Err(format!(
            "unsupported focus-switch history schema version {}",
            parsed.version
        ));
    }
    let mut map = BTreeMap::new();
    for bucket in parsed.buckets {
        if bucket.count == 0 {
            continue;
        }
        let aligned = FocusSwitchTracker::bucket_start(bucket.start_ms);
        let entry = map.entry(aligned).or_insert(0u32);
        *entry = entry.saturating_add(bucket.count);
    }
    Ok(map)
}

fn start_persistence_worker(
    path: PathBuf,
    tracker: FocusSwitchTracker,
) -> io::Result<FocusSwitchRuntime> {
    let (sender, receiver) = mpsc::channel::<PersistenceMessage>();
    let join = thread::Builder::new()
        .name("unfocus-focus-switches".into())
        .spawn(move || {
            while let Ok(message) = receiver.recv() {
                match message {
                    PersistenceMessage::Flush(mut pending) => {
                        let mut shutdown = false;
                        // Drain any coalesced flushes so we only write the newest state.
                        while let Ok(next) = receiver.try_recv() {
                            match next {
                                PersistenceMessage::Flush(newer) => pending = newer,
                                PersistenceMessage::Shutdown => {
                                    shutdown = true;
                                    break;
                                }
                            }
                        }
                        if let Err(error) = write_buckets_atomically(&path, &pending) {
                            eprintln!(
                                "could not persist focus switches to {}: {error}",
                                path.display()
                            );
                        }
                        if shutdown {
                            break;
                        }
                    }
                    PersistenceMessage::Shutdown => break,
                }
            }
        })?;
    Ok(FocusSwitchRuntime {
        tracker,
        persistence: Arc::new(PersistenceWorker {
            sender,
            join: Some(join),
        }),
    })
}

fn write_buckets_atomically(path: &Path, buckets: &[PersistedBucket]) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "focus-switch path has no parent directory",
        )
    })?;
    fs::create_dir_all(parent)?;
    let permissions = existing_file_permissions(path)?;
    let payload = PersistedFocusSwitches {
        version: STORAGE_SCHEMA_VERSION,
        buckets: buckets.to_vec(),
    };
    let bytes = serde_json::to_vec(&payload)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

    let temp_name = format!(
        ".{STORAGE_FILE_NAME}.{}.{}.tmp",
        std::process::id(),
        TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed)
    );
    let temp_path = parent.join(temp_name);
    let mut file: File = create_new_file_with_permissions(&temp_path, permissions.as_ref())?;
    let write_result = (|| -> io::Result<()> {
        file.write_all(&bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    if let Err(error) = replace_file_atomically(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    Ok(())
}

fn epoch_ms(now: SystemTime) -> u64 {
    let duration = now.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[tauri::command]
pub(crate) fn get_focus_switch_summary(
    window: WebviewWindow,
    focus_switches: State<'_, FocusSwitchHandle>,
) -> Result<LocalSnapshot<FocusSwitchSummary>, String> {
    authorize_main_caller(window.label())?;
    Ok(focus_switches.snapshot(epoch_ms(SystemTime::now())))
}

#[tauri::command]
pub(crate) fn get_focus_switch_range(
    window: WebviewWindow,
    boundaries: Vec<u64>,
    focus_switches: State<'_, FocusSwitchHandle>,
) -> Result<Vec<u64>, String> {
    authorize_main_caller(window.label())?;
    focus_switches.range_counts(&boundaries, epoch_ms(SystemTime::now()))
}

#[tauri::command]
pub(crate) fn retry_focus_switch_history(
    window: WebviewWindow,
    focus_switches: State<'_, FocusSwitchHandle>,
) -> Result<StorageLoadHealth, String> {
    authorize_main_caller(window.label())?;
    Ok(focus_switches.retry_load(epoch_ms(SystemTime::now())))
}

#[tauri::command]
pub(crate) fn start_new_focus_switch_history(
    window: WebviewWindow,
    focus_switches: State<'_, FocusSwitchHandle>,
) -> Result<StorageLoadHealth, String> {
    authorize_main_caller(window.label())?;
    focus_switches.start_new(epoch_ms(SystemTime::now()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    static TEST_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_config_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "unfocus-focus-switches-{name}-{}-{}",
            std::process::id(),
            TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn ext(id: u64) -> Option<Option<FocusTarget>> {
        Some(Some(FocusTarget {
            id,
            is_unfocus: false,
            app_name: None,
        }))
    }

    fn unfocus(id: u64) -> Option<Option<FocusTarget>> {
        Some(Some(FocusTarget {
            id,
            is_unfocus: true,
            app_name: None,
        }))
    }

    #[test]
    fn startup_and_same_window_do_not_record_switches() {
        let mut tracker = FocusSwitchTracker::default();
        let t0 = 1_700_000_000_000;

        assert!(!tracker.observe(t0, ext(10), Some(0)));
        assert!(!tracker.observe(t0 + 2_000, ext(10), Some(1)));
        assert_eq!(tracker.summary(t0 + 2_000).last_day_switches, 0);
        assert!(tracker.summary(t0 + 2_000).probe_available);
    }

    #[test]
    fn switching_between_external_windows_counts_transitions_and_ignores_unfocus() {
        let mut tracker = FocusSwitchTracker::default();
        let t0 = 1_700_000_000_000;

        // Baseline: App A
        assert!(!tracker.observe(t0, ext(1), Some(0)));
        // Switch to App B -> +1
        assert!(tracker.observe(t0 + 2_000, ext(2), Some(0)));
        // Unfocus overlay opens -> ignored
        assert!(!tracker.observe(t0 + 4_000, unfocus(99), Some(0)));
        // Returns to App B -> still 1 total
        assert!(!tracker.observe(t0 + 6_000, ext(2), Some(0)));
        // Unfocus opens, then user lands on App C -> +1 (2 total)
        assert!(!tracker.observe(t0 + 8_000, unfocus(99), Some(0)));
        assert!(tracker.observe(t0 + 10_000, ext(3), Some(0)));

        let summary = tracker.summary(t0 + 10_000);
        assert_eq!(summary.last_day_switches, 2);
        assert_eq!(summary.last_week_switches, 2);
    }

    #[test]
    fn probe_failures_afk_and_suspend_gaps_reset_baseline_without_fabricating_switches() {
        let mut tracker = FocusSwitchTracker::default();
        let t0 = 1_700_000_000_000;

        assert!(!tracker.observe(t0, ext(1), Some(0)));
        // Probe failure resets baseline
        assert!(!tracker.observe(t0 + 2_000, None, Some(0)));
        assert!(!tracker.summary(t0 + 2_000).probe_available);
        // Recovery on a different window is a fresh baseline, not a switch
        assert!(!tracker.observe(t0 + 4_000, ext(2), Some(0)));
        assert!(tracker.summary(t0 + 4_000).probe_available);

        // AFK resets baseline
        assert!(!tracker.observe(t0 + 6_000, ext(2), Some(AFK_THRESHOLD_SECONDS)));
        assert!(!tracker.observe(t0 + 8_000, ext(3), Some(0)));

        // Suspend / large wall-clock gap resets baseline
        assert!(!tracker.observe(t0 + 8_000 + MAX_CONTINUITY_GAP_MS + 1_000, ext(4), Some(0)));

        assert_eq!(tracker.summary(t0 + 100_000).last_day_switches, 0);
    }

    #[test]
    fn range_counts_align_with_hour_and_day_boundaries() {
        let mut tracker = FocusSwitchTracker::default();
        let hour0 = BUCKET_MS * 4 * 10_000; // aligned to an exact hour
        let hour1 = hour0 + 4 * BUCKET_MS;
        let hour2 = hour1 + 4 * BUCKET_MS;

        // 2 switches in hour0
        tracker.observe(hour0, ext(1), Some(0));
        tracker.observe(hour0 + 2_000, ext(2), Some(0));
        tracker.observe(hour0 + 4_000, ext(1), Some(0));

        // 1 switch in hour1
        tracker.observe(hour1, ext(1), Some(0));
        tracker.observe(hour1 + 2_000, ext(3), Some(0));

        let counts = tracker
            .range_counts(&[hour0, hour1, hour2], hour2)
            .expect("valid boundaries");
        assert_eq!(counts, vec![2, 1]);
    }

    #[test]
    fn persistence_roundtrip_and_corrupt_file_recovery() {
        let dir = temp_config_dir("roundtrip");
        let t0 = 1_700_000_000_000;

        {
            let handle = FocusSwitchHandle::initialize_at(&dir, t0);
            handle.observe(t0, ext(1), Some(0));
            handle.observe(t0 + 2_000, ext(2), Some(0));
            // Advance past write throttle so it flushes
            handle.observe(t0 + WRITE_THROTTLE_MS + 2_000, ext(3), Some(0));
        }

        // Reload from disk (worker dropped & joined above)
        let reloaded = FocusSwitchHandle::initialize_at(&dir, t0 + WRITE_THROTTLE_MS + 5_000);
        let snap = reloaded.snapshot(t0 + WRITE_THROTTLE_MS + 5_000);
        assert_eq!(snap.data.expect("loaded").last_day_switches, 2);

        // Corrupt file -> unavailable until start_new
        let file_path = dir.join(STORAGE_FILE_NAME);
        fs::write(&file_path, b"{not valid json").expect("write corrupt");
        let corrupt = FocusSwitchHandle::initialize_at(&dir, t0 + WRITE_THROTTLE_MS + 10_000);
        assert_eq!(
            corrupt.diagnostics().category,
            Some(StorageFailureCategory::Invalid)
        );
        let recovered = corrupt
            .start_new(t0 + WRITE_THROTTLE_MS + 12_000)
            .expect("start_new succeeds");
        assert_eq!(recovered, StorageLoadHealth::available());
        assert_eq!(
            corrupt
                .snapshot(t0 + WRITE_THROTTLE_MS + 12_000)
                .data
                .expect("fresh")
                .last_day_switches,
            0
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
