// src-tauri/src/break_ledger.rs
//! Local-only ledger of break outcomes (shown, natural, suppressed, manual).
//!
//! Observe-only for the timer: write failures never stop reminders. No
//! keylogging, window titles, or telemetry.

use crate::storage_recovery::{
    canonical_bytes_unchanged, create_new_file_with_permissions, existing_file_permissions,
    quarantine_invalid_hard_link, replace_file_atomically, LoadFailure, LocalSnapshot,
    PersistenceWorker, StorageDiagnostic, StorageFailureCategory, StorageLoadHealth,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const LEDGER_FILE_NAME: &str = "break-events.json";
const JOURNAL_FILE_NAME: &str = "break-events-journal.json";
const JOURNAL_LIMIT: usize = 128;
const LEDGER_SCHEMA_VERSION: u32 = 1;
/// Ninety local days can exceed ninety elapsed days across a clock change.
const RETENTION_SECONDS: u64 = 91 * 24 * 60 * 60;
/// The dashboard's week summary window, deliberately independent of how long
/// events are retained. Retention is storage; this is what "last seven days"
/// means on screen.
const WEEK_SECONDS: u64 = 7 * 24 * 60 * 60;
const MILLIS_PER_SECOND: u64 = 1_000;
const MAX_RANGE_MS: u64 = 31 * 24 * 60 * 60 * MILLIS_PER_SECOND;

static LEDGER_TEMP_FILE_ID: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
static TEST_LEDGER_PERSIST_FAILURE: Mutex<Option<PathBuf>> = Mutex::new(None);

#[cfg(test)]
static TEST_WORKER_START_FAILURES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum BreakEventKind {
    /// Scheduled break presented with a multi-monitor overlay.
    ScheduledShown,
    /// Idle long enough that the break was credited without an overlay.
    NaturalIdle,
    /// Fullscreen active; break phase kept without showing the overlay.
    FullscreenSuppress,
    /// User started the configured break immediately.
    ManualTakeBreak,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BreakEvent {
    at_ms: u64,
    kind: BreakEventKind,
    work_minutes: u64,
    break_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedBreakLedger {
    version: u32,
    events: Vec<BreakEvent>,
    // Journal only. Keep the snapshot compatible with existing readers.
    #[serde(skip_serializing_if = "Option::is_none")]
    merged_len: Option<usize>,
}

impl Default for PersistedBreakLedger {
    fn default() -> Self {
        Self {
            version: LEDGER_SCHEMA_VERSION,
            events: Vec::new(),
            merged_len: None,
        }
    }
}

#[derive(Debug, Default)]
struct LedgerFiles {
    snapshot: PersistedBreakLedger,
    pending: Vec<BreakEvent>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BreakLedgerSummary {
    pub(crate) window_label: String,
    pub(crate) window_seconds: u64,
    pub(crate) scheduled_shown: u64,
    pub(crate) natural_idle: u64,
    pub(crate) fullscreen_suppress: u64,
    pub(crate) manual_take_break: u64,
    pub(crate) week_scheduled_shown: u64,
    pub(crate) week_natural_idle: u64,
    pub(crate) week_fullscreen_suppress: u64,
    pub(crate) week_manual_take_break: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BreakRangeRecord {
    pub(crate) at_ms: u64,
    pub(crate) kind: BreakEventKind,
}

#[derive(Debug)]
struct BreakLedgerRuntime {
    events: Vec<BreakEvent>,
    persistence: Option<PersistenceWorker<BreakEvent>>,
}

#[derive(Debug)]
enum BreakLedgerStorageState {
    Available(BreakLedgerRuntime),
    Unavailable(LoadFailure),
}

#[derive(Debug, Clone)]
pub(crate) struct BreakLedgerHandle {
    inner: Arc<Mutex<BreakLedgerStorageState>>,
    path: Arc<PathBuf>,
    recovery: Arc<Mutex<()>>,
}

impl BreakLedgerHandle {
    pub(crate) fn initialize(config_dir: &Path) -> Self {
        Self::initialize_at(config_dir, epoch_ms(SystemTime::now()))
    }

    fn initialize_at(config_dir: &Path, now_ms: u64) -> Self {
        let path = config_dir.join(LEDGER_FILE_NAME);
        let state = match load_ledger_runtime(&path, now_ms) {
            Ok(runtime) => BreakLedgerStorageState::Available(runtime),
            Err(failure) => BreakLedgerStorageState::Unavailable(failure),
        };
        Self {
            inner: Arc::new(Mutex::new(state)),
            path: Arc::new(path),
            recovery: Arc::new(Mutex::new(())),
        }
    }

    #[cfg(test)]
    fn new_with_path(path: PathBuf) -> Self {
        let runtime =
            start_persistence_worker(path.clone(), LedgerFiles::default()).expect("worker starts");
        Self {
            inner: Arc::new(Mutex::new(BreakLedgerStorageState::Available(runtime))),
            path: Arc::new(path),
            recovery: Arc::new(Mutex::new(())),
        }
    }

    /// Append one outcome in memory and queue it for persistence. While the
    /// canonical ledger is unavailable, outcomes are deliberately not
    /// invented in memory and no worker exists to write another file.
    pub(crate) fn record(
        &self,
        kind: BreakEventKind,
        work_minutes: u64,
        break_seconds: u64,
        now_ms: u64,
    ) {
        let Ok(mut storage) = self.inner.lock() else {
            return;
        };
        let BreakLedgerStorageState::Available(runtime) = &mut *storage else {
            return;
        };
        let Some(worker) = &runtime.persistence else {
            return;
        };
        let event = BreakEvent {
            at_ms: now_ms,
            kind,
            work_minutes,
            break_seconds,
        };
        runtime.events.push(event.clone());
        prune_events(&mut runtime.events, now_ms);
        let queued = worker.send(event);
        drop(storage);
        if !queued {
            eprintln!("could not queue break event for persistence; keeping it in memory");
        }
    }

    pub(crate) fn shutdown(&self) {
        let worker = {
            let Ok(mut storage) = self.inner.lock() else {
                return;
            };
            let BreakLedgerStorageState::Available(runtime) = &mut *storage else {
                return;
            };
            runtime.persistence.take()
        };
        // The worker drains outside the ledger lock.
        drop(worker);
    }

    pub(crate) fn snapshot(&self, now_ms: u64) -> LocalSnapshot<BreakLedgerSummary> {
        let Ok(storage) = self.inner.lock() else {
            return LocalSnapshot::unavailable(StorageFailureCategory::Read);
        };
        match &*storage {
            BreakLedgerStorageState::Available(runtime) => {
                LocalSnapshot::available(summarize_events(&runtime.events, now_ms))
            }
            BreakLedgerStorageState::Unavailable(failure) => {
                LocalSnapshot::unavailable(failure.category)
            }
        }
    }

    pub(crate) fn diagnostics(&self) -> StorageDiagnostic {
        let Ok(storage) = self.inner.lock() else {
            return LoadFailure::read("break ledger state lock is poisoned").diagnostic();
        };
        match &*storage {
            BreakLedgerStorageState::Available(_) => StorageDiagnostic::available(),
            BreakLedgerStorageState::Unavailable(failure) => failure.diagnostic(),
        }
    }

    pub(crate) fn retry_load(&self, now_ms: u64) -> StorageLoadHealth {
        let Ok(_recovery) = self.recovery.lock() else {
            return StorageLoadHealth::unavailable(StorageFailureCategory::Read);
        };
        if self.is_available() {
            return StorageLoadHealth::available();
        }
        self.retry_load_locked(now_ms)
    }

    pub(crate) fn start_new_after_invalid(&self, now_ms: u64) -> Result<StorageLoadHealth, String> {
        let _recovery = self
            .recovery
            .lock()
            .map_err(|_| "break history recovery is unavailable".to_owned())?;
        if self.failure_category()? != StorageFailureCategory::Invalid {
            return Err("start-new is only available for invalid break history".into());
        }

        let mut invalid = Vec::new();
        let files = load_ledger(&self.path, now_ms, Some(&mut invalid)).map_err(|failure| {
            self.publish_failure(failure);
            "break history could not be read; retry is still available".to_owned()
        })?;
        // Start the idle worker before replacing any damaged file.
        let runtime = start_persistence_worker((*self.path).clone(), files)
            .map_err(|_| "break history persistence could not start".to_owned())?;
        for (path, contents) in invalid {
            self.replace_invalid(&path, &contents)?;
        }
        let mut storage = self
            .inner
            .lock()
            .map_err(|_| "break history recovery is unavailable".to_owned())?;
        *storage = BreakLedgerStorageState::Available(runtime);
        Ok(StorageLoadHealth::available())
    }

    fn replace_invalid(&self, path: &Path, contents: &[u8]) -> Result<(), String> {
        quarantine_invalid_hard_link(path, contents).map_err(|error| {
            self.publish_failure(LoadFailure::invalid(format!(
                "could not preserve invalid {}: {error}",
                path.display()
            )));
            "invalid break history could not be preserved".to_owned()
        })?;
        let temp_path =
            prepare_ledger_file(path, &PersistedBreakLedger::default()).map_err(|error| {
                self.publish_failure(LoadFailure::invalid(format!(
                    "invalid {} was preserved, but a new ledger could not be prepared: {error}",
                    path.display()
                )));
                "a new break history could not be started".to_owned()
            })?;
        let unchanged = match canonical_bytes_unchanged(path, contents) {
            Ok(unchanged) => unchanged,
            Err(error) => {
                let _ = fs::remove_file(&temp_path);
                self.publish_failure(LoadFailure::read(format!(
                    "could not complete the final canonical recheck for {}: {error}",
                    path.display()
                )));
                return Err(
                    "break history could not be rechecked; retry is still available".into(),
                );
            }
        };
        if !unchanged {
            let _ = fs::remove_file(&temp_path);
            return Err(
                "break history changed while recovery was being prepared; retry to load it"
                    .to_owned(),
            );
        }
        if let Err(error) = replace_file_atomically(&temp_path, path) {
            let _ = fs::remove_file(&temp_path);
            return Err(format!("a new break history could not be started: {error}"));
        }
        Ok(())
    }

    fn retry_load_locked(&self, now_ms: u64) -> StorageLoadHealth {
        match load_ledger_runtime(&self.path, now_ms) {
            Ok(runtime) => {
                if let Ok(mut storage) = self.inner.lock() {
                    *storage = BreakLedgerStorageState::Available(runtime);
                    StorageLoadHealth::available()
                } else {
                    StorageLoadHealth::unavailable(StorageFailureCategory::Read)
                }
            }
            Err(failure) => {
                let health = failure.health();
                self.publish_failure(failure);
                health
            }
        }
    }

    fn is_available(&self) -> bool {
        self.inner
            .lock()
            .is_ok_and(|storage| matches!(&*storage, BreakLedgerStorageState::Available(_)))
    }

    fn failure_category(&self) -> Result<StorageFailureCategory, String> {
        let storage = self
            .inner
            .lock()
            .map_err(|_| "break history recovery is unavailable".to_owned())?;
        match &*storage {
            BreakLedgerStorageState::Available(_) => {
                Err("break history is already available".into())
            }
            BreakLedgerStorageState::Unavailable(failure) => Ok(failure.category),
        }
    }

    fn publish_failure(&self, failure: LoadFailure) {
        if let Ok(mut storage) = self.inner.lock() {
            *storage = BreakLedgerStorageState::Unavailable(failure);
        }
    }

    pub(crate) fn range(
        &self,
        start_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<BreakRangeRecord>, String> {
        if end_ms <= start_ms {
            return Err("range must have endMs greater than startMs".into());
        }
        if end_ms.saturating_sub(start_ms) > MAX_RANGE_MS {
            return Err(format!(
                "range must not exceed {MAX_RANGE_MS} elapsed milliseconds"
            ));
        }

        let storage = self
            .inner
            .lock()
            .map_err(|_| "break history is unavailable".to_owned())?;
        let BreakLedgerStorageState::Available(runtime) = &*storage else {
            return Err("break history is unavailable".into());
        };
        Ok(events_in_range(&runtime.events, start_ms, end_ms))
    }
}

fn start_persistence_worker(path: PathBuf, files: LedgerFiles) -> io::Result<BreakLedgerRuntime> {
    #[cfg(test)]
    if TEST_WORKER_START_FAILURES.lock().is_ok_and(|mut targets| {
        targets
            .iter()
            .position(|target| target == &path)
            .map(|index| targets.remove(index))
            .is_some()
    }) {
        return Err(io::Error::other("injected worker startup failure"));
    }

    let mut events = files.snapshot.events.clone();
    events.extend_from_slice(&files.pending);
    let persistence = PersistenceWorker::start("break-ledger-persistence", move |receiver| {
        persistence_worker(path, files, receiver);
    })?;
    Ok(BreakLedgerRuntime {
        events,
        persistence: Some(persistence),
    })
}

fn persistence_worker(path: PathBuf, mut files: LedgerFiles, receiver: mpsc::Receiver<BreakEvent>) {
    use mpsc::RecvTimeoutError::{Disconnected, Timeout};

    let mut retry_in = None;
    loop {
        let next = match retry_in {
            Some(delay) => receiver.recv_timeout(delay),
            None => receiver.recv().map_err(|_| Disconnected),
        };
        let shutting_down = matches!(next, Err(Disconnected));
        match next {
            Ok(first) => {
                files.pending.push(first);
                files.pending.extend(receiver.try_iter());
            }
            Err(Disconnected) if retry_in.is_none() => return,
            // A failed final write is still dirty, even if no new break arrives.
            Err(Timeout | Disconnected) => {}
        }
        retry_in = match files.flush(&path) {
            Ok(()) => None,
            Err(error) => {
                eprintln!("could not persist break event ledger: {error}");
                let delay = retry_in.map_or(Duration::from_secs(1), |delay| delay * 2);
                Some(delay.min(Duration::from_secs(30)))
            }
        };
        if shutting_down {
            return;
        }
    }
}

impl LedgerFiles {
    fn flush(&mut self, path: &Path) -> io::Result<()> {
        let journal_path = path.with_file_name(JOURNAL_FILE_NAME);
        if let Some(last) = self.pending.last() {
            let now_ms = last.at_ms;
            prune_events(&mut self.pending, now_ms);
        }
        while !self.pending.is_empty() {
            let count = self.pending.len().min(JOURNAL_LIMIT);
            let batch = &self.pending[..count];
            let now_ms = batch[count - 1].at_ms;
            let compact =
                count == JOURNAL_LIMIT || now_ms.saturating_sub(batch[0].at_ms) >= day_ms();
            if compact {
                prune_events(&mut self.snapshot.events, now_ms);
            }
            let base_len = self.snapshot.events.len();
            // Make the whole batch durable before replacing the larger snapshot.
            persist_ledger(
                &journal_path,
                &PersistedBreakLedger {
                    events: batch.to_vec(),
                    merged_len: compact.then_some(base_len + count),
                    ..Default::default()
                },
            )?;
            if !compact {
                return Ok(());
            }
            self.snapshot.events.extend_from_slice(batch);
            if let Err(error) = persist_ledger(path, &self.snapshot) {
                self.snapshot.events.truncate(base_len);
                return Err(error);
            }
            self.pending.drain(..count);
            if let Err(error) = fs::remove_file(&journal_path) {
                eprintln!("could not remove merged break journal: {error}");
            }
        }
        Ok(())
    }
}

fn epoch_ms(now: SystemTime) -> u64 {
    now.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn retention_ms() -> u64 {
    RETENTION_SECONDS.saturating_mul(MILLIS_PER_SECOND)
}

fn day_ms() -> u64 {
    24 * 60 * 60 * MILLIS_PER_SECOND
}

fn week_ms() -> u64 {
    WEEK_SECONDS.saturating_mul(MILLIS_PER_SECOND)
}

fn prune_events(events: &mut Vec<BreakEvent>, now_ms: u64) {
    let cutoff = now_ms.saturating_sub(retention_ms());
    // A clock correction must not erase a previous outcome. Reject invalid
    // future timestamps when loading and omit them from the live summary.
    events.retain(|event| event.at_ms >= cutoff);
}

fn summarize_events(events: &[BreakEvent], now_ms: u64) -> BreakLedgerSummary {
    let day_cutoff = now_ms.saturating_sub(day_ms());
    let week_cutoff = now_ms.saturating_sub(week_ms());
    let mut day = Counts::default();
    let mut week = Counts::default();
    for event in events {
        if event.at_ms > now_ms {
            continue;
        }
        if event.at_ms >= week_cutoff {
            week.add(event.kind);
        }
        if event.at_ms >= day_cutoff {
            day.add(event.kind);
        }
    }
    BreakLedgerSummary {
        window_label: "Last 24 hours".into(),
        window_seconds: 24 * 60 * 60,
        scheduled_shown: day.scheduled_shown,
        natural_idle: day.natural_idle,
        fullscreen_suppress: day.fullscreen_suppress,
        manual_take_break: day.manual_take_break,
        week_scheduled_shown: week.scheduled_shown,
        week_natural_idle: week.natural_idle,
        week_fullscreen_suppress: week.fullscreen_suppress,
        week_manual_take_break: week.manual_take_break,
    }
}

fn events_in_range(events: &[BreakEvent], start_ms: u64, end_ms: u64) -> Vec<BreakRangeRecord> {
    let mut records: Vec<_> = events
        .iter()
        .filter(|event| event.at_ms >= start_ms && event.at_ms < end_ms)
        .map(|event| BreakRangeRecord {
            at_ms: event.at_ms,
            kind: event.kind,
        })
        .collect();
    records.sort_by_key(|record| record.at_ms);
    records
}

#[derive(Default)]
struct Counts {
    scheduled_shown: u64,
    natural_idle: u64,
    fullscreen_suppress: u64,
    manual_take_break: u64,
}

impl Counts {
    fn add(&mut self, kind: BreakEventKind) {
        match kind {
            BreakEventKind::ScheduledShown => {
                self.scheduled_shown = self.scheduled_shown.saturating_add(1);
            }
            BreakEventKind::NaturalIdle => {
                self.natural_idle = self.natural_idle.saturating_add(1);
            }
            BreakEventKind::FullscreenSuppress => {
                self.fullscreen_suppress = self.fullscreen_suppress.saturating_add(1);
            }
            BreakEventKind::ManualTakeBreak => {
                self.manual_take_break = self.manual_take_break.saturating_add(1);
            }
        }
    }
}

fn ledger_from_bytes(
    contents: &[u8],
    now_ms: u64,
    journal: bool,
) -> Result<PersistedBreakLedger, LoadFailure> {
    let ledger = serde_json::from_slice::<PersistedBreakLedger>(contents).map_err(|error| {
        LoadFailure::invalid(format!("break ledger content is malformed: {error}"))
    })?;
    if ledger.version != LEDGER_SCHEMA_VERSION
        || (journal && ledger.events.len() > JOURNAL_LIMIT)
        || ledger
            .merged_len
            .is_some_and(|len| !journal || len < ledger.events.len() || ledger.events.is_empty())
        || ledger
            .events
            .iter()
            .any(|event| event.at_ms > now_ms || event.break_seconds == 0)
    {
        return Err(LoadFailure::invalid(
            "break ledger content is unsupported or invalid",
        ));
    }
    Ok(ledger)
}

fn load_ledger(
    path: &Path,
    now_ms: u64,
    mut invalid: Option<&mut Vec<(PathBuf, Vec<u8>)>>,
) -> Result<LedgerFiles, LoadFailure> {
    let mut read = |file: &Path, journal| {
        let contents = match fs::read(file) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(PersistedBreakLedger::default())
            }
            Err(error) => {
                return Err(LoadFailure::read(format!(
                    "could not read {}: {error}",
                    file.display()
                )))
            }
        };
        match ledger_from_bytes(&contents, now_ms, journal) {
            Err(error) => {
                let Some(recover) = &mut invalid else {
                    return Err(error);
                };
                recover.push((file.to_owned(), contents));
                Ok(PersistedBreakLedger::default())
            }
            Ok(ledger) => Ok(ledger),
        }
    };
    let mut snapshot = read(path, false)?;
    let journal = read(&path.with_file_name(JOURNAL_FILE_NAME), true)?;
    let mut pending = journal.events;
    // A crash can leave both copies. Match the exact batch at its recorded
    // position before today's pruning, preserving legitimate equal outcomes.
    if let (Some(len), Some(last)) = (journal.merged_len, pending.last()) {
        prune_events(&mut snapshot.events, last.at_ms);
        if snapshot.events.len() == len && snapshot.events.ends_with(&pending) {
            pending.clear();
        }
    }
    prune_events(&mut snapshot.events, now_ms);
    prune_events(&mut pending, now_ms);
    Ok(LedgerFiles { snapshot, pending })
}

fn load_ledger_runtime(path: &Path, now_ms: u64) -> Result<BreakLedgerRuntime, LoadFailure> {
    let files = load_ledger(path, now_ms, None)?;
    start_persistence_worker(path.to_path_buf(), files).map_err(|error| {
        LoadFailure::read(format!(
            "could not start persistence for {}: {error}",
            path.display()
        ))
    })
}

fn create_ledger_temp_file(path: &Path) -> io::Result<(PathBuf, File)> {
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "break ledger path has no parent",
        )
    })?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_else(|| "break-events".into());
    let permissions = existing_file_permissions(path)?;
    #[cfg(unix)]
    let permissions = permissions.or_else(|| {
        use std::os::unix::fs::PermissionsExt;
        Some(fs::Permissions::from_mode(0o600))
    });

    for _ in 0..100 {
        let id = LEDGER_TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let temp_path = parent.join(format!(".{name}.{}.{id}.tmp", std::process::id()));
        match create_new_file_with_permissions(&temp_path, permissions.as_ref()) {
            Ok(file) => return Ok((temp_path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate a break ledger temporary file",
    ))
}

fn prepare_ledger_file(path: &Path, ledger: &PersistedBreakLedger) -> io::Result<PathBuf> {
    #[cfg(test)]
    if TEST_LEDGER_PERSIST_FAILURE.lock().is_ok_and(|mut target| {
        if target.as_deref() == Some(path) {
            target.take();
            true
        } else {
            false
        }
    }) {
        return Err(io::Error::other("injected break ledger write failure"));
    }

    let parent = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "break ledger path has no parent",
        )
    })?;
    fs::create_dir_all(parent)?;

    let serialized = serde_json::to_vec(ledger).map_err(io::Error::other)?;
    let (temp_path, mut temp_file) = create_ledger_temp_file(path)?;
    let write_result = temp_file
        .write_all(&serialized)
        .and_then(|()| temp_file.write_all(b"\n"))
        .and_then(|()| temp_file.sync_all());
    drop(temp_file);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    Ok(temp_path)
}

fn persist_ledger(path: &Path, ledger: &PersistedBreakLedger) -> io::Result<()> {
    let temp_path = prepare_ledger_file(path, ledger)?;
    if let Err(error) = replace_file_atomically(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn get_break_summary(
    window: tauri::WebviewWindow,
    ledger: tauri::State<'_, BreakLedgerHandle>,
) -> Result<LocalSnapshot<BreakLedgerSummary>, String> {
    crate::authorize_main_caller(window.label())?;
    Ok(ledger.snapshot(epoch_ms(SystemTime::now())))
}

#[tauri::command]
pub(crate) async fn retry_break_ledger(
    window: tauri::WebviewWindow,
    ledger: tauri::State<'_, BreakLedgerHandle>,
) -> Result<StorageLoadHealth, String> {
    crate::authorize_main_caller(window.label())?;
    let ledger = ledger.inner().clone();
    tauri::async_runtime::spawn_blocking(move || ledger.retry_load(epoch_ms(SystemTime::now())))
        .await
        .map_err(|_| "break history retry could not run".to_owned())
}

#[tauri::command]
pub(crate) async fn start_new_break_ledger(
    window: tauri::WebviewWindow,
    ledger: tauri::State<'_, BreakLedgerHandle>,
) -> Result<StorageLoadHealth, String> {
    crate::authorize_main_caller(window.label())?;
    let ledger = ledger.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        ledger.start_new_after_invalid(epoch_ms(SystemTime::now()))
    })
    .await
    .map_err(|_| "break history recovery could not run".to_owned())?
}

#[tauri::command]
pub(crate) fn get_break_range(
    window: tauri::WebviewWindow,
    ledger: tauri::State<'_, BreakLedgerHandle>,
    start_ms: u64,
    end_ms: u64,
) -> Result<Vec<BreakRangeRecord>, String> {
    crate::authorize_main_caller(window.label())?;
    ledger.range(start_ms, end_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_DIRECTORY_ID: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory {
        path: PathBuf,
    }

    impl TestDirectory {
        fn new() -> Self {
            for _ in 0..100 {
                let id = TEST_DIRECTORY_ID.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!(
                    "unfocus-break-ledger-tests-{}-{id}",
                    std::process::id()
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self { path },
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("test directory should be created: {error}"),
                }
            }
            panic!("could not allocate a break ledger test directory")
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn records_distinguishable_outcomes_and_counts_windows() {
        let t0 = 1_700_000_000_000_u64;
        let events = vec![
            BreakEvent {
                at_ms: t0,
                kind: BreakEventKind::ScheduledShown,
                work_minutes: 20,
                break_seconds: 20,
            },
            BreakEvent {
                at_ms: t0 + 60_000,
                kind: BreakEventKind::NaturalIdle,
                work_minutes: 20,
                break_seconds: 20,
            },
            BreakEvent {
                at_ms: t0 + 120_000,
                kind: BreakEventKind::FullscreenSuppress,
                work_minutes: 20,
                break_seconds: 20,
            },
            BreakEvent {
                at_ms: t0 + 180_000,
                kind: BreakEventKind::ManualTakeBreak,
                work_minutes: 20,
                break_seconds: 20,
            },
            // Older than one day but inside the week.
            BreakEvent {
                at_ms: t0 + 180_000 - (2 * day_ms()),
                kind: BreakEventKind::ScheduledShown,
                work_minutes: 20,
                break_seconds: 20,
            },
        ];
        let summary = summarize_events(&events, t0 + 180_000);
        assert_eq!(summary.scheduled_shown, 1);
        assert_eq!(summary.natural_idle, 1);
        assert_eq!(summary.fullscreen_suppress, 1);
        assert_eq!(summary.manual_take_break, 1);
        assert_eq!(summary.week_scheduled_shown, 2);
        assert_eq!(summary.week_natural_idle, 1);
    }

    #[test]
    fn week_counts_exclude_events_older_than_seven_days() {
        // Ten days old: older than the seven-day week window this test
        // guards, but well inside the ninety-day retention window, so the
        // event must remain in storage yet be excluded from every `week_*`
        // count. This is exactly the gap `records_distinguishable_outcomes_and_counts_windows`
        // could not catch: its two-day-old event passes under both a 7-day
        // and a 90-day cutoff, which is why the regression (week_cutoff
        // derived from retention instead of a dedicated week window) shipped
        // unnoticed. If `week_cutoff` reverts to `now_ms.saturating_sub(retention_ms())`,
        // this event falls back inside the (90-day) window and every
        // `week_*` assertion below fails.
        let now_ms = 1_700_000_000_000_u64;
        let ten_days_ago = now_ms - (10 * day_ms());
        let mut events = vec![BreakEvent {
            at_ms: ten_days_ago,
            kind: BreakEventKind::ScheduledShown,
            work_minutes: 20,
            break_seconds: 20,
        }];

        // Storage: retention is at least ninety days, so a ten-day-old event must not
        // be pruned.
        prune_events(&mut events, now_ms);
        assert_eq!(
            events.len(),
            1,
            "an event within the ninety-day retention window must remain in storage"
        );

        // Presentation: the dashboard's week window is seven days, so the
        // same event must not be counted there.
        let summary = summarize_events(&events, now_ms);
        assert_eq!(summary.week_scheduled_shown, 0);
        assert_eq!(summary.week_natural_idle, 0);
        assert_eq!(summary.week_fullscreen_suppress, 0);
        assert_eq!(summary.week_manual_take_break, 0);
    }

    #[test]
    fn restart_restores_events() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let t0 = 1_700_000_000_000_u64;
        let first = BreakLedgerHandle::new_with_path(path);
        first.record(BreakEventKind::ScheduledShown, 20, 20, t0);
        first.record(BreakEventKind::NaturalIdle, 20, 20, t0 + 1_000);
        first.record(BreakEventKind::ManualTakeBreak, 25, 30, t0 + 2_000);
        drop(first);

        let reloaded = BreakLedgerHandle::initialize_at(&dir.path, t0 + 2_000);
        let summary = reloaded
            .snapshot(t0 + 2_000)
            .data
            .expect("restored runtime");
        assert_eq!(summary.scheduled_shown, 1);
        assert_eq!(summary.natural_idle, 1);
        assert_eq!(summary.manual_take_break, 1);
    }

    #[test]
    fn a_transient_failure_of_the_last_write_is_retried_on_exit() {
        let dir = TestDirectory::new();
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);
        crate::storage_recovery::inject_replacement_failure(dir.path.join(JOURNAL_FILE_NAME));
        handle.record(BreakEventKind::ManualTakeBreak, 20, 20, now);
        assert_eq!(handle.snapshot(now).data.unwrap().manual_take_break, 1);
        drop(handle);
        let reopened = BreakLedgerHandle::initialize_at(&dir.path, now);
        assert_eq!(reopened.snapshot(now).data.unwrap().manual_take_break, 1);
    }

    #[test]
    fn quit_drains_queued_outcomes_and_stops_the_schedulers_remaining_handle() {
        let dir = TestDirectory::new();
        let now = 1_700_000_000_000;
        let app = BreakLedgerHandle::initialize_at(&dir.path, now);
        let scheduler = app.clone();
        let (started, release) =
            crate::storage_recovery::install_replacement_barrier(dir.path.join(JOURNAL_FILE_NAME));
        scheduler.record(BreakEventKind::ScheduledShown, 20, 20, now);
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        scheduler.record(BreakEventKind::ManualTakeBreak, 20, 20, now + 1);
        let (finished, done) = mpsc::channel();
        let quitting = std::thread::spawn(move || {
            app.shutdown();
            finished.send(()).unwrap();
        });
        let early = done.recv_timeout(Duration::from_millis(50));
        release.send(()).unwrap();
        quitting.join().unwrap();
        assert_eq!(early, Err(mpsc::RecvTimeoutError::Timeout));
        scheduler.record(BreakEventKind::NaturalIdle, 20, 20, now + 2);
        assert_eq!(scheduler.snapshot(now + 2).data.unwrap().natural_idle, 0);
        let restored = BreakLedgerHandle::initialize_at(&dir.path, now + 2);
        let summary = restored.snapshot(now + 2).data.unwrap();
        assert_eq!(
            (
                summary.scheduled_shown,
                summary.manual_take_break,
                summary.natural_idle
            ),
            (1, 1, 0)
        );
    }

    #[test]
    fn delayed_persistence_does_not_delay_record() {
        use std::{sync::mpsc, thread, time::Duration};

        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let handle = BreakLedgerHandle::new_with_path(path.clone());
        let (started_rx, release_tx) = crate::storage_recovery::install_replacement_barrier(
            path.with_file_name(JOURNAL_FILE_NAME),
        );
        let (recorded_tx, recorded_rx) = mpsc::channel();

        let recorder = thread::spawn(move || {
            handle.record(BreakEventKind::ScheduledShown, 20, 20, 1_700_000_000_000);
            let _ = recorded_tx.send(());
        });

        started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("persistence should start");
        let returned_while_persistence_was_blocked =
            recorded_rx.recv_timeout(Duration::from_millis(100)).is_ok();
        release_tx.send(()).expect("release persistence");
        recorder.join().expect("record thread");

        assert!(
            returned_while_persistence_was_blocked,
            "record must return without waiting for persistence"
        );
    }

    #[test]
    fn prune_drops_events_outside_retention() {
        let t0 = 1_700_000_000_000_u64;
        let mut events = vec![
            BreakEvent {
                at_ms: t0,
                kind: BreakEventKind::ScheduledShown,
                work_minutes: 20,
                break_seconds: 20,
            },
            BreakEvent {
                at_ms: t0.saturating_sub(retention_ms() + 1_000),
                kind: BreakEventKind::NaturalIdle,
                work_minutes: 20,
                break_seconds: 20,
            },
        ];

        prune_events(&mut events, t0);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, BreakEventKind::ScheduledShown);
    }

    #[test]
    fn oldest_visible_day_survives_a_fall_back_hour() {
        let dir = TestDirectory::new();
        let start = 1_700_000_000_000;
        // Ten minutes before the end of 90 local days with one repeated hour.
        let now = start + 90 * day_ms() + 50 * 60_000;
        let ledger = BreakLedgerHandle::initialize_at(&dir.path, start);
        ledger.record(BreakEventKind::ScheduledShown, 20, 20, start);
        drop(ledger);
        let reopened = BreakLedgerHandle::initialize_at(&dir.path, now);
        let oldest = reopened.range(start, start + day_ms()).unwrap();
        assert_eq!(oldest.len(), 1);
        assert_eq!(oldest[0].at_ms, start);
        assert_eq!(reopened.snapshot(now).data.unwrap().week_scheduled_shown, 0);
    }

    #[test]
    fn retention_keeps_ninety_days_at_minimum_work_interval() {
        const EXPECTED_EVENTS: usize = 90 * 24 * 60;
        const ONE_MINUTE_MS: u64 = 60_000;
        let t0 = 1_700_000_000_000_u64;
        let mut events = Vec::with_capacity(EXPECTED_EVENTS);
        for index in 0..EXPECTED_EVENTS {
            events.push(BreakEvent {
                at_ms: t0 + index as u64 * ONE_MINUTE_MS,
                kind: BreakEventKind::ScheduledShown,
                work_minutes: 1,
                break_seconds: 20,
            });
        }
        let now_ms = t0 + EXPECTED_EVENTS as u64 * ONE_MINUTE_MS;

        prune_events(&mut events, now_ms);

        assert_eq!(events.len(), EXPECTED_EVENTS);
    }

    #[test]
    fn dense_ledger_accepts_one_more_event_without_rewriting_the_entire_history() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let start = 1_700_000_000_000;
        let events = (0..129_600_u64)
            .map(|index| BreakEvent {
                at_ms: start + index * 60_000,
                kind: BreakEventKind::NaturalIdle,
                work_minutes: 1,
                break_seconds: 20,
            })
            .collect();
        let old = PersistedBreakLedger {
            events,
            ..Default::default()
        };
        let mut legacy_bytes = serde_json::to_vec_pretty(&old).unwrap();
        legacy_bytes.push(b'\n');
        fs::write(&path, legacy_bytes).unwrap();
        let before = fs::read(&path).unwrap();
        let now = start + 90 * day_ms();
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);
        handle.record(BreakEventKind::NaturalIdle, 1, 20, now);
        drop(handle);
        assert!(fs::read(&path).unwrap() == before);
        let journal = dir.path.join(JOURNAL_FILE_NAME);
        let bytes = fs::metadata(&journal).unwrap().len();
        eprintln!(
            "129600 outcomes: {} bytes, one more outcome: {bytes} bytes",
            before.len()
        );
        assert!(bytes < 512);
        let restored = BreakLedgerHandle::initialize_at(&dir.path, now);
        assert_eq!(restored.range(now, now + 1).unwrap().len(), 1);
        assert_eq!(restored.range(start, start + 1).unwrap().len(), 1);
    }

    #[test]
    fn compaction_recovers_on_either_side_of_replacement_without_losing_equal_events() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let journal = dir.path.join(JOURNAL_FILE_NAME);
        let now = 1_700_000_000_000;
        let first = BreakLedgerHandle::initialize_at(&dir.path, now);
        for _ in 0..127 {
            first.record(BreakEventKind::NaturalIdle, 1, 20, now);
        }
        drop(first);
        assert!(journal.is_file());
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);
        let (started, release) = crate::storage_recovery::install_replacement_barrier(path.clone());
        handle.record(BreakEventKind::NaturalIdle, 1, 20, now);
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        let full = fs::read(&journal).unwrap();
        let before = BreakLedgerHandle::initialize_at(&dir.path, now);
        assert_eq!(before.range(now, now + 1).unwrap().len(), 128);
        drop(before);
        release.send(()).unwrap();
        drop(handle);
        assert!(!journal.exists());
        let merged: PersistedBreakLedger =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(merged.events.len(), 128);
        // Crash after the snapshot rename but before removing the full journal.
        fs::write(&journal, full).unwrap();
        let restored = BreakLedgerHandle::initialize_at(&dir.path, now);
        assert_eq!(restored.range(now, now + 1).unwrap().len(), 128);
        restored.record(BreakEventKind::NaturalIdle, 1, 20, now);
        drop(restored);
        let again = BreakLedgerHandle::initialize_at(&dir.path, now);
        assert_eq!(again.range(now, now + 1).unwrap().len(), 129);
    }

    #[test]
    fn daily_compaction_keeps_previous_pending_events_after_a_failed_merge() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);
        for _ in 0..2 {
            crate::storage_recovery::inject_replacement_failure(path.clone());
        }
        handle.record(BreakEventKind::ScheduledShown, 20, 20, now);
        handle.record(BreakEventKind::NaturalIdle, 20, 20, now + day_ms());
        drop(handle);
        assert!(!path.exists());
        let next = now + day_ms() + 1;
        let reopened = BreakLedgerHandle::initialize_at(&dir.path, next);
        assert_eq!(reopened.range(now, next).unwrap().len(), 2);
        reopened.record(BreakEventKind::ScheduledShown, 20, 20, next);
        drop(reopened);
        let merged: PersistedBreakLedger =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(merged.events.len(), 3);
    }

    #[test]
    fn invalid_journal_is_preserved_and_recovered_without_resetting_a_valid_ledger() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let journal = dir.path.join(JOURNAL_FILE_NAME);
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);
        handle.record(BreakEventKind::ScheduledShown, 20, 20, now);
        handle.record(BreakEventKind::ManualTakeBreak, 20, 20, now + day_ms());
        drop(handle);
        let bytes = fs::read(&path).unwrap();
        fs::write(&journal, b"damaged journal").unwrap();
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now + day_ms());
        assert!(!handle.is_available());
        handle.start_new_after_invalid(now + day_ms()).unwrap();
        assert_eq!(handle.range(now, now + day_ms() + 1).unwrap().len(), 2);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let backup = fs::read_dir(&dir.path)
            .unwrap()
            .flatten()
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("break-events-journal.json.invalid-")
            })
            .unwrap();
        assert_eq!(fs::read(backup.path()).unwrap(), b"damaged journal");
    }

    #[test]
    fn a_backwards_clock_step_keeps_the_previous_outcome_when_time_catches_up() {
        let dir = TestDirectory::new();
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);
        handle.record(BreakEventKind::ManualTakeBreak, 20, 20, now);
        handle.record(BreakEventKind::ScheduledShown, 20, 20, now - 1_000);
        assert_eq!(
            handle.snapshot(now - 1_000).data.unwrap().manual_take_break,
            0
        );
        assert_eq!(handle.snapshot(now).data.unwrap().manual_take_break, 1);
        drop(handle);
        let restored = BreakLedgerHandle::initialize_at(&dir.path, now);
        assert_eq!(restored.range(now - 1_000, now + 1).unwrap().len(), 2);
    }

    #[test]
    fn burst_compacts_bounded_batches_and_preserves_each_outcome_across_restart() {
        let dir = TestDirectory::new();
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);
        for index in 0..260 {
            handle.record(BreakEventKind::NaturalIdle, 1, 20, now + index);
        }
        drop(handle);
        let journal = dir.path.join(JOURNAL_FILE_NAME);
        let raw = fs::read(&journal).unwrap();
        let pending: PersistedBreakLedger = serde_json::from_slice(&raw).unwrap();
        assert_eq!(pending.events.len(), 4);
        let raw_snapshot = fs::read(dir.path.join(LEDGER_FILE_NAME)).unwrap();
        let snapshot: serde_json::Value = serde_json::from_slice(&raw_snapshot).unwrap();
        assert_eq!(snapshot.as_object().unwrap().len(), 2);
        assert_eq!(snapshot["events"].as_array().unwrap().len(), 256);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&journal).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let restored = BreakLedgerHandle::initialize_at(&dir.path, now + 260);
        let records = restored.range(now, now + 260).unwrap();
        assert!(records.iter().map(|record| record.at_ms).eq(now..now + 260));
        drop(restored);
        fs::write(&journal, raw_snapshot).unwrap();
        let invalid = BreakLedgerHandle::initialize_at(&dir.path, now + 260);
        assert!(
            !invalid.is_available(),
            "oversized journals must be rejected"
        );
    }

    #[test]
    fn failed_write_leaves_previous_complete_ledger() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let t0 = 1_700_000_000_000_u64;
        let original = PersistedBreakLedger {
            version: LEDGER_SCHEMA_VERSION,
            merged_len: None,
            events: vec![BreakEvent {
                at_ms: t0,
                kind: BreakEventKind::ScheduledShown,
                work_minutes: 20,
                break_seconds: 20,
            }],
        };
        persist_ledger(&path, &original).expect("seed");
        let bytes = fs::read(&path).expect("read");

        crate::storage_recovery::inject_replacement_failure(path.clone());
        let result = persist_ledger(
            &path,
            &PersistedBreakLedger {
                version: LEDGER_SCHEMA_VERSION,
                merged_len: None,
                events: vec![BreakEvent {
                    at_ms: t0 + 1,
                    kind: BreakEventKind::NaturalIdle,
                    work_minutes: 20,
                    break_seconds: 20,
                }],
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&path).expect("previous remains"), bytes);
        assert_eq!(fs::read_dir(&dir.path).unwrap().count(), 1);
    }

    #[test]
    fn malformed_ledger_is_preserved_and_unavailable() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let original = b"{nope";
        fs::write(&path, original).expect("garbage");

        let handle = BreakLedgerHandle::initialize_at(&dir.path, 1_700_000_000_000);

        assert_eq!(fs::read(&path).expect("read"), original);
        let snapshot = handle.snapshot(1_700_000_000_000);
        assert!(snapshot.data.is_none());
        assert_eq!(
            snapshot.load_health.recovery,
            crate::storage_recovery::StorageRecovery::RetryOrStartNew
        );
        assert!(handle.range(1, 2).is_err());
    }

    #[test]
    fn read_failure_stays_unavailable_until_retry_starts_one_canonical_worker() {
        let dir = TestDirectory::new();
        let blocked_config = dir.path.join("blocked-config");
        fs::write(&blocked_config, b"blocker").expect("block config directory");
        let canonical = blocked_config.join(LEDGER_FILE_NAME);
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&blocked_config, now);

        assert_eq!(&*handle.path, &canonical);
        assert_eq!(
            handle.snapshot(now).load_health.recovery,
            crate::storage_recovery::StorageRecovery::Retry
        );
        handle.record(BreakEventKind::ScheduledShown, 20, 20, now);
        assert_eq!(
            fs::read(&blocked_config).expect("blocker untouched"),
            b"blocker"
        );
        assert!(handle.range(now, now + 1).is_err());
        assert!(handle.start_new_after_invalid(now).is_err());

        fs::remove_file(&blocked_config).expect("remove blocker");
        fs::create_dir(&blocked_config).expect("create config directory");
        persist_ledger(
            &canonical,
            &PersistedBreakLedger {
                version: LEDGER_SCHEMA_VERSION,
                merged_len: None,
                events: Vec::new(),
            },
        )
        .expect("write repaired ledger");

        assert_eq!(handle.retry_load(now), StorageLoadHealth::available());
        assert!(handle.snapshot(now).data.is_some());
        handle.record(BreakEventKind::ManualTakeBreak, 20, 20, now);
        drop(handle);
        let persisted: PersistedBreakLedger = serde_json::from_slice(
            &fs::read(canonical.with_file_name(JOURNAL_FILE_NAME)).expect("persisted record"),
        )
        .expect("valid ledger");
        assert_eq!(persisted.events.len(), 1);
    }

    #[test]
    fn failed_retry_preserves_invalid_ledger_bytes_and_state() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let original = b"invalid ledger";
        fs::write(&path, original).expect("seed invalid ledger");
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);

        let health = handle.retry_load(now);

        assert_eq!(
            health.status,
            crate::storage_recovery::StorageLoadStatus::Unavailable
        );
        assert_eq!(
            health.recovery,
            crate::storage_recovery::StorageRecovery::RetryOrStartNew
        );
        assert_eq!(fs::read(path).expect("canonical unchanged"), original);
        assert!(handle.snapshot(now).data.is_none());
    }

    #[test]
    fn invalid_start_new_quarantines_exact_bytes_and_writes_empty_ledger() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let original = b"invalid ledger bytes\0";
        fs::write(&path, original).expect("seed invalid ledger");
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);

        assert_eq!(
            handle.start_new_after_invalid(now).expect("start new"),
            StorageLoadHealth::available()
        );

        let persisted: PersistedBreakLedger =
            serde_json::from_slice(&fs::read(&path).expect("new canonical")).expect("valid empty");
        assert_eq!(persisted.version, LEDGER_SCHEMA_VERSION);
        assert!(persisted.events.is_empty());
        let quarantines: Vec<_> = fs::read_dir(&dir.path)
            .expect("siblings")
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("break-events.json.invalid-")
            })
            .collect();
        assert_eq!(quarantines.len(), 1);
        assert_eq!(
            fs::read(quarantines[0].path()).expect("quarantine"),
            original
        );
        assert!(handle.snapshot(now).data.is_some());
    }

    #[cfg(unix)]
    #[test]
    fn start_new_preserves_restrictive_canonical_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        fs::write(&path, b"invalid ledger bytes").expect("seed invalid ledger");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .expect("restrict canonical permissions");
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);

        handle
            .start_new_after_invalid(now)
            .expect("start new break history");

        assert_eq!(
            fs::metadata(path).expect("metadata").permissions().mode() & 0o7777,
            0o600
        );
    }

    #[test]
    fn failed_quarantine_or_replacement_preserves_invalid_ledger_bytes() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let original = b"invalid ledger bytes";
        fs::write(&path, original).expect("seed invalid ledger");
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);
        crate::storage_recovery::TEST_QUARANTINE_FAILURES
            .lock()
            .expect("hook")
            .push(path.clone());

        assert!(handle.start_new_after_invalid(now).is_err());
        assert_eq!(fs::read(&path).expect("after quarantine failure"), original);

        *TEST_LEDGER_PERSIST_FAILURE.lock().expect("hook") = Some(path.clone());
        assert!(handle.start_new_after_invalid(now).is_err());
        assert_eq!(
            fs::read(&path).expect("after replacement failure"),
            original
        );
        assert!(handle.snapshot(now).data.is_none());
    }

    #[test]
    fn start_new_worker_failure_preserves_invalid_canonical_and_unavailable_state() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let original = b"invalid ledger bytes";
        fs::write(&path, original).expect("seed invalid ledger");
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);
        let before = handle.diagnostics();
        TEST_WORKER_START_FAILURES
            .lock()
            .expect("hook")
            .push(path.clone());

        assert!(handle.start_new_after_invalid(now).is_err());

        assert_eq!(fs::read(&path).expect("canonical unchanged"), original);
        assert!(handle.snapshot(now).data.is_none());
        let after = handle.diagnostics();
        assert_eq!(after.status, before.status);
        assert_eq!(after.recovery, before.recovery);
        assert_eq!(after.category, before.category);
        assert_eq!(after.error, before.error);
    }

    #[test]
    fn concurrent_external_ledger_repair_is_not_overwritten() {
        use std::time::Duration;

        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        fs::write(&path, b"invalid ledger bytes").expect("seed invalid ledger");
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);
        let repaired = PersistedBreakLedger {
            version: LEDGER_SCHEMA_VERSION,
            merged_len: None,
            events: Vec::new(),
        };
        let (started, release) = crate::storage_recovery::install_replacement_barrier(path.clone());
        let recovering = handle.clone();
        let recovery = std::thread::spawn(move || recovering.start_new_after_invalid(now));
        started
            .recv_timeout(Duration::from_secs(1))
            .expect("recovery reaches final validation");

        persist_ledger(&path, &repaired).expect("external repair replaces canonical file");
        let repaired_bytes = fs::read(&path).expect("repaired bytes");
        release.send(()).expect("release recovery");

        assert!(recovery.join().expect("recovery thread").is_err());
        assert_eq!(
            fs::read(&path).expect("canonical remains repaired"),
            repaired_bytes
        );
        assert!(handle.snapshot(now).data.is_none());
        assert_eq!(handle.retry_load(now), StorageLoadHealth::available());
    }

    #[test]
    fn canonical_removal_at_final_recheck_publishes_read_failure() {
        use std::time::Duration;

        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        fs::write(&path, b"invalid ledger bytes").expect("seed invalid ledger");
        let now = 1_700_000_000_000;
        let handle = BreakLedgerHandle::initialize_at(&dir.path, now);
        let (started, release) = crate::storage_recovery::install_replacement_barrier(path.clone());
        let recovering = handle.clone();
        let recovery = std::thread::spawn(move || recovering.start_new_after_invalid(now));
        started
            .recv_timeout(Duration::from_secs(1))
            .expect("recovery reaches final canonical recheck");

        fs::remove_file(&path).expect("remove canonical ledger");
        release.send(()).expect("release recovery");

        assert!(recovery.join().expect("recovery thread").is_err());
        assert_eq!(
            handle.snapshot(now).load_health,
            StorageLoadHealth::unavailable(StorageFailureCategory::Read)
        );
        assert!(
            handle.start_new_after_invalid(now).is_err(),
            "read failures must remove start-new capability"
        );
        assert_eq!(handle.retry_load(now), StorageLoadHealth::available());
    }

    #[test]
    fn worker_start_failure_is_unavailable_and_retry_recovers() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        persist_ledger(
            &path,
            &PersistedBreakLedger {
                version: LEDGER_SCHEMA_VERSION,
                merged_len: None,
                events: Vec::new(),
            },
        )
        .expect("seed valid ledger");
        TEST_WORKER_START_FAILURES
            .lock()
            .expect("hook")
            .push(path.clone());

        let handle = BreakLedgerHandle::initialize_at(&dir.path, 1_700_000_000_000);

        assert!(handle.snapshot(1_700_000_000_000).data.is_none());
        assert_eq!(
            handle.retry_load(1_700_000_000_000),
            StorageLoadHealth::available()
        );
        assert!(handle.snapshot(1_700_000_000_000).data.is_some());
    }

    #[test]
    fn future_timestamps_are_rejected_on_load() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let now = 1_700_000_000_000_u64;
        persist_ledger(
            &path,
            &PersistedBreakLedger {
                version: LEDGER_SCHEMA_VERSION,
                merged_len: None,
                events: vec![BreakEvent {
                    at_ms: now + 60_000,
                    kind: BreakEventKind::ScheduledShown,
                    work_minutes: 20,
                    break_seconds: 20,
                }],
            },
        )
        .expect("seed future");
        let original = fs::read(&path).expect("read future bytes");
        let failure = load_ledger(&path, now, None).expect_err("future event is invalid");
        assert_eq!(failure.category, StorageFailureCategory::Invalid);
        assert_eq!(fs::read(&path).expect("bytes remain"), original);
    }

    #[test]
    fn range_rejects_empty_or_reversed_windows() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let handle = BreakLedgerHandle::new_with_path(path);
        let t0 = 1_700_000_000_000_u64;

        assert!(
            handle.range(t0, t0).is_err(),
            "empty windows must be rejected"
        );
        assert!(
            handle.range(t0 + 1, t0).is_err(),
            "reversed windows must be rejected"
        );
    }

    #[test]
    fn range_rejects_windows_longer_than_thirty_one_days() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let handle = BreakLedgerHandle::new_with_path(path);
        let t0 = 1_700_000_000_000_u64;
        let thirty_one_days_ms = 31 * day_ms();

        assert!(
            handle.range(t0, t0 + thirty_one_days_ms).is_ok(),
            "exactly thirty-one elapsed days must be accepted"
        );
        assert!(
            handle.range(t0, t0 + thirty_one_days_ms + 1).is_err(),
            "windows wider than thirty-one elapsed days must be rejected"
        );
    }

    #[test]
    fn range_returns_filtered_chronological_privacy_preserving_records() {
        let dir = TestDirectory::new();
        let path = dir.path.join(LEDGER_FILE_NAME);
        let handle = BreakLedgerHandle::new_with_path(path);
        let t0 = 1_700_000_000_000_u64;

        let mut storage = handle.inner.lock().expect("lock");
        let BreakLedgerStorageState::Available(runtime) = &mut *storage else {
            panic!("test ledger should be available");
        };
        runtime.events = vec![
            BreakEvent {
                at_ms: t0 + 120_000,
                kind: BreakEventKind::ManualTakeBreak,
                work_minutes: 25,
                break_seconds: 30,
            },
            BreakEvent {
                at_ms: t0 + 20_000,
                kind: BreakEventKind::ScheduledShown,
                work_minutes: 20,
                break_seconds: 20,
            },
            BreakEvent {
                at_ms: t0 + 80_000,
                kind: BreakEventKind::NaturalIdle,
                work_minutes: 15,
                break_seconds: 10,
            },
            BreakEvent {
                at_ms: t0 + 200_000,
                kind: BreakEventKind::FullscreenSuppress,
                work_minutes: 20,
                break_seconds: 20,
            },
        ];
        drop(storage);

        let events = handle
            .range(t0 + 10_000, t0 + 150_000)
            .expect("range succeeds");
        let serialized = serde_json::to_value(&events).expect("serialize range");

        assert_eq!(
            serialized,
            serde_json::json!([
                {
                    "atMs": t0 + 20_000,
                    "kind": "scheduledShown"
                },
                {
                    "atMs": t0 + 80_000,
                    "kind": "naturalIdle"
                },
                {
                    "atMs": t0 + 120_000,
                    "kind": "manualTakeBreak"
                }
            ])
        );
    }
}
