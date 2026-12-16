//! Schema v1/v2 atomic storage, migration, and recovery for focus switches.

use super::engine::{
    sanitize_anchor_apps, sanitize_single_line_text, FocusEngine, FocusPreferences, ParkedImpulse,
    DEFAULT_DAILY_GOAL_BLOCKS, INITIAL_REST_CRESCENTS, MAX_ANCHOR_TASK_CHARS,
    MAX_DAILY_GOAL_BLOCKS, MAX_IMPULSE_CHARS, MAX_PARKED_IMPULSES, MAX_REST_CRESCENTS,
    MAX_TZ_OFFSET_MINUTES, MIN_TZ_OFFSET_MINUTES,
};
use crate::storage_recovery::{
    canonical_bytes_unchanged, create_new_file_with_permissions, existing_file_permissions,
    quarantine_invalid_hard_link, replace_file_atomically, LoadFailure,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc,
    },
    thread,
};

pub(super) const STORAGE_FILE_NAME: &str = "focus-switches.json";
pub(super) const STORAGE_SCHEMA_VERSION_V1: u32 = 1;
pub(super) const STORAGE_SCHEMA_VERSION: u32 = 2;

static TEMP_FILE_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PersistedBucket {
    pub(super) start_ms: u64,
    pub(super) count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PersistedDailyBlock {
    pub(super) day_index: i64,
    pub(super) blocks: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PersistedParkedImpulse {
    pub(super) id: u64,
    pub(super) text: String,
    pub(super) created_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PersistedFocusPreferences {
    pub(super) daily_goal_blocks: u32,
    pub(super) drift_whisper_enabled: bool,
    pub(super) anchor_task: String,
    pub(super) anchor_apps: Vec<String>,
    pub(super) tz_offset_minutes: i32,
    pub(super) day_start_hour: u8,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistedFocusSwitchesV1 {
    version: u32,
    buckets: Vec<PersistedBucket>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PersistedFocusSwitches {
    pub(super) version: u32,
    pub(super) buckets: Vec<PersistedBucket>,
    pub(super) daily_blocks: Vec<PersistedDailyBlock>,
    pub(super) current_streak_days: u32,
    pub(super) rest_crescents: u8,
    pub(super) last_goal_met_day: Option<i64>,
    #[serde(default)]
    pub(super) active_day_index: Option<i64>,
    #[serde(default)]
    pub(super) in_progress_block_ms: u64,
    pub(super) preferences: PersistedFocusPreferences,
    #[serde(default)]
    pub(super) whisper_snoozed_until_ms: Option<u64>,
    pub(super) parked_impulses: Vec<PersistedParkedImpulse>,
    #[serde(default)]
    pub(super) next_impulse_id: u64,
}

#[derive(Debug)]
pub(super) enum PersistenceMessage {
    Flush(PersistedFocusSwitches),
    FlushSync(PersistedFocusSwitches, mpsc::Sender<io::Result<()>>),
    Shutdown,
}

#[derive(Debug)]
pub(super) struct PersistenceWorker {
    pub(super) sender: mpsc::Sender<PersistenceMessage>,
    pub(super) join: Option<thread::JoinHandle<()>>,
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
pub(super) struct FocusSwitchRuntime {
    pub(super) engine: FocusEngine,
    pub(super) persistence: Arc<PersistenceWorker>,
}

#[derive(Debug)]
pub(super) enum FocusSwitchStorageState {
    Available(Box<FocusSwitchRuntime>),
    Unavailable(LoadFailure),
}

pub(super) fn load_runtime(path: &Path, now_ms: u64) -> Result<FocusSwitchRuntime, LoadFailure> {
    let mut engine = match fs::read(path) {
        Ok(bytes) => parse_persisted_to_engine(&bytes, now_ms).map_err(LoadFailure::invalid)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => FocusEngine {
            last_persisted_ms: Some(now_ms),
            ..FocusEngine::default()
        },
        Err(error) => {
            return Err(LoadFailure::read(format!(
                "could not read {}: {error}",
                path.display()
            )));
        }
    };
    engine.prune(now_ms);
    start_persistence_worker(path.to_path_buf(), engine)
        .map_err(|error| LoadFailure::read(format!("could not start focus-switch worker: {error}")))
}

pub(super) fn parse_persisted_to_engine(bytes: &[u8], now_ms: u64) -> Result<FocusEngine, String> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("invalid focus-switch history JSON: {error}"))?;
    let version = value
        .get("version")
        .and_then(Value::as_u64)
        .ok_or_else(|| "missing focus-switch history schema version".to_owned())?;

    match version {
        v if v == u64::from(STORAGE_SCHEMA_VERSION_V1) => {
            let parsed: PersistedFocusSwitchesV1 = serde_json::from_slice(bytes)
                .map_err(|error| format!("invalid v1 focus-switch history JSON: {error}"))?;
            debug_assert_eq!(parsed.version, STORAGE_SCHEMA_VERSION_V1);
            let mut engine = FocusEngine {
                buckets: normalize_buckets(parsed.buckets),
                rest_crescents: INITIAL_REST_CRESCENTS,
                preferences: FocusPreferences {
                    daily_goal_blocks: DEFAULT_DAILY_GOAL_BLOCKS,
                    ..FocusPreferences::default()
                },
                dirty: true,
                last_persisted_ms: None,
                ..FocusEngine::default()
            };
            engine.prune(now_ms);
            Ok(engine)
        }
        v if v == u64::from(STORAGE_SCHEMA_VERSION) => {
            let parsed: PersistedFocusSwitches = serde_json::from_slice(bytes)
                .map_err(|error| format!("invalid v2 focus-switch history JSON: {error}"))?;
            debug_assert_eq!(parsed.version, STORAGE_SCHEMA_VERSION);
            Ok(engine_from_v2(parsed, now_ms))
        }
        other => Err(format!(
            "unsupported focus-switch history schema version {other}"
        )),
    }
}

fn normalize_buckets(raw: Vec<PersistedBucket>) -> BTreeMap<u64, u32> {
    let mut map = BTreeMap::new();
    for bucket in raw {
        if bucket.count == 0 {
            continue;
        }
        let aligned = FocusEngine::bucket_start(bucket.start_ms);
        let entry = map.entry(aligned).or_insert(0u32);
        *entry = entry.saturating_add(bucket.count);
    }
    map
}

fn normalize_daily_blocks(raw: Vec<PersistedDailyBlock>) -> BTreeMap<i64, u32> {
    let mut map = BTreeMap::new();
    for item in raw {
        if item.blocks == 0 {
            continue;
        }
        let entry = map.entry(item.day_index).or_insert(0u32);
        *entry = entry.saturating_add(item.blocks);
    }
    map
}

fn normalize_parked_impulses(
    raw: Vec<PersistedParkedImpulse>,
    persisted_next_id: u64,
) -> (Vec<ParkedImpulse>, u64) {
    let mut seen_ids = HashSet::new();
    let mut cleaned = Vec::new();
    let mut max_id = 0_u64;
    for item in raw {
        let Some(text) = sanitize_single_line_text(&item.text, MAX_IMPULSE_CHARS) else {
            continue;
        };
        let id = if item.id > 0 && seen_ids.insert(item.id) {
            item.id
        } else {
            let candidate = max_id.saturating_add(1).max(1);
            seen_ids.insert(candidate);
            candidate
        };
        max_id = max_id.max(id);
        cleaned.push(ParkedImpulse {
            id,
            text,
            created_at_ms: item.created_at_ms,
        });
    }
    if cleaned.len() > MAX_PARKED_IMPULSES {
        let overflow = cleaned.len() - MAX_PARKED_IMPULSES;
        cleaned.drain(..overflow);
    }
    let next_id = persisted_next_id.max(max_id.saturating_add(1)).max(1);
    (cleaned, next_id)
}

fn engine_from_v2(parsed: PersistedFocusSwitches, now_ms: u64) -> FocusEngine {
    let (parked_impulses, next_impulse_id) =
        normalize_parked_impulses(parsed.parked_impulses, parsed.next_impulse_id);
    let preferences = FocusPreferences {
        daily_goal_blocks: parsed
            .preferences
            .daily_goal_blocks
            .clamp(1, MAX_DAILY_GOAL_BLOCKS),
        drift_whisper_enabled: parsed.preferences.drift_whisper_enabled,
        anchor_task: sanitize_single_line_text(
            &parsed.preferences.anchor_task,
            MAX_ANCHOR_TASK_CHARS,
        )
        .unwrap_or_default(),
        anchor_apps: sanitize_anchor_apps(&parsed.preferences.anchor_apps),
        tz_offset_minutes: parsed
            .preferences
            .tz_offset_minutes
            .clamp(MIN_TZ_OFFSET_MINUTES, MAX_TZ_OFFSET_MINUTES),
        day_start_hour: parsed.preferences.day_start_hour.min(23),
    };
    let mut engine = FocusEngine {
        buckets: normalize_buckets(parsed.buckets),
        daily_blocks: normalize_daily_blocks(parsed.daily_blocks),
        current_streak_days: parsed.current_streak_days,
        rest_crescents: parsed.rest_crescents.min(MAX_REST_CRESCENTS),
        last_goal_met_day: parsed.last_goal_met_day,
        active_day_index: parsed.active_day_index,
        in_progress_block_ms: parsed.in_progress_block_ms,
        preferences,
        whisper_snoozed_until_ms: parsed.whisper_snoozed_until_ms.filter(|&u| u > now_ms),
        parked_impulses,
        next_impulse_id,
        last_persisted_ms: Some(now_ms),
        dirty: false,
        ..FocusEngine::default()
    };
    engine.prune(now_ms);
    engine
}

pub(super) fn snapshot_from_engine(engine: &FocusEngine) -> PersistedFocusSwitches {
    PersistedFocusSwitches {
        version: STORAGE_SCHEMA_VERSION,
        buckets: engine
            .buckets
            .iter()
            .filter(|(_, &count)| count > 0)
            .map(|(&start_ms, &count)| PersistedBucket { start_ms, count })
            .collect(),
        daily_blocks: engine
            .daily_blocks
            .iter()
            .filter(|(_, &blocks)| blocks > 0)
            .map(|(&day_index, &blocks)| PersistedDailyBlock { day_index, blocks })
            .collect(),
        current_streak_days: engine.current_streak_days,
        rest_crescents: engine.rest_crescents.min(MAX_REST_CRESCENTS),
        last_goal_met_day: engine.last_goal_met_day,
        active_day_index: engine.active_day_index,
        in_progress_block_ms: engine.in_progress_block_ms,
        preferences: PersistedFocusPreferences {
            daily_goal_blocks: engine.preferences.daily_goal_blocks,
            drift_whisper_enabled: engine.preferences.drift_whisper_enabled,
            anchor_task: engine.preferences.anchor_task.clone(),
            anchor_apps: engine.preferences.anchor_apps.clone(),
            tz_offset_minutes: engine.preferences.tz_offset_minutes,
            day_start_hour: engine.preferences.day_start_hour,
        },
        whisper_snoozed_until_ms: engine.whisper_snoozed_until_ms,
        parked_impulses: engine
            .parked_impulses
            .iter()
            .map(|item| PersistedParkedImpulse {
                id: item.id,
                text: item.text.clone(),
                created_at_ms: item.created_at_ms,
            })
            .collect(),
        next_impulse_id: engine.next_impulse_id,
    }
}

pub(super) fn start_persistence_worker(
    path: PathBuf,
    engine: FocusEngine,
) -> io::Result<FocusSwitchRuntime> {
    let (sender, receiver) = mpsc::channel::<PersistenceMessage>();
    let join = thread::Builder::new()
        .name("unfocus-focus-switches".into())
        .spawn(move || persistence_worker_loop(&path, &receiver))?;
    Ok(FocusSwitchRuntime {
        engine,
        persistence: Arc::new(PersistenceWorker {
            sender,
            join: Some(join),
        }),
    })
}

fn persistence_worker_loop(path: &Path, receiver: &mpsc::Receiver<PersistenceMessage>) {
    while let Ok(message) = receiver.recv() {
        let (mut pending, mut sync_replies, mut shutdown) = match message {
            PersistenceMessage::Flush(snapshot) => (snapshot, Vec::new(), false),
            PersistenceMessage::FlushSync(snapshot, reply) => (snapshot, vec![reply], false),
            PersistenceMessage::Shutdown => break,
        };
        while let Ok(next) = receiver.try_recv() {
            match next {
                PersistenceMessage::Flush(newer) => pending = newer,
                PersistenceMessage::FlushSync(newer, reply) => {
                    pending = newer;
                    sync_replies.push(reply);
                }
                PersistenceMessage::Shutdown => {
                    shutdown = true;
                    break;
                }
            }
        }
        let result = write_snapshot_atomically(path, &pending);
        if let Err(ref error) = result {
            eprintln!(
                "could not persist focus switches to {}: {error}",
                path.display()
            );
        }
        send_sync_replies(sync_replies, result);
        if shutdown {
            break;
        }
    }
}

fn send_sync_replies(replies: Vec<mpsc::Sender<io::Result<()>>>, result: io::Result<()>) {
    match result {
        Ok(()) => {
            for reply in replies {
                let _ = reply.send(Ok(()));
            }
        }
        Err(error) => {
            let kind = error.kind();
            let msg = error.to_string();
            for reply in replies {
                let _ = reply.send(Err(io::Error::new(kind, msg.clone())));
            }
        }
    }
}

pub(super) fn prepare_snapshot_file(
    path: &Path,
    payload: &PersistedFocusSwitches,
) -> io::Result<PathBuf> {
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "focus-switch path has no parent directory",
        )
    })?;
    fs::create_dir_all(parent)?;
    let permissions = existing_file_permissions(path)?;
    let bytes = serde_json::to_vec(payload)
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
    Ok(temp_path)
}

pub(super) fn write_snapshot_atomically(
    path: &Path,
    payload: &PersistedFocusSwitches,
) -> io::Result<()> {
    let temp_path = prepare_snapshot_file(path, payload)?;
    if let Err(error) = replace_file_atomically(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    Ok(())
}

pub(super) fn reset_invalid_storage(
    path: &Path,
    now_ms: u64,
) -> Result<Option<FocusSwitchRuntime>, String> {
    let current_bytes = fs::read(path)
        .map_err(|error| format!("could not read focus-switch file for reset: {error}"))?;
    if parse_persisted_to_engine(&current_bytes, now_ms).is_ok() {
        return Ok(None);
    }

    let _ = quarantine_invalid_hard_link(path, &current_bytes)
        .map_err(|error| format!("could not quarantine invalid focus-switch file: {error}"))?;
    let empty_engine = FocusEngine {
        last_persisted_ms: Some(now_ms),
        ..FocusEngine::default()
    };
    let payload = snapshot_from_engine(&empty_engine);
    let temp_path = prepare_snapshot_file(path, &payload)
        .map_err(|error| format!("could not prepare focus-switch file: {error}"))?;
    let unchanged = canonical_bytes_unchanged(path, &current_bytes).map_err(|error| {
        let _ = fs::remove_file(&temp_path);
        format!("could not recheck focus-switch file before replacement: {error}")
    })?;
    if !unchanged {
        let _ = fs::remove_file(&temp_path);
        return Err("focus-switch file changed during recovery".into());
    }
    let runtime = start_persistence_worker(path.to_path_buf(), empty_engine).map_err(|error| {
        let _ = fs::remove_file(&temp_path);
        format!("could not start focus-switch persistence worker: {error}")
    })?;
    if let Err(error) = replace_file_atomically(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("could not initialize focus-switch file: {error}"));
    }
    Ok(Some(runtime))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus_switches::engine::{
        FocusObserveInput, FocusPreferencesInput, DAY_MS, WRITE_THROTTLE_MS,
    };
    use crate::focus_switches::FocusSwitchHandle;
    use crate::probes::FocusTarget;
    use crate::storage_recovery::{StorageFailureCategory, StorageLoadHealth};

    static TEST_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_config_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "unfocus-focus-switches-storage-{name}-{}-{}",
            std::process::id(),
            TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn parked_impulses_sanitize_control_chars_bound_to_20_and_never_persist_ephemeral_recent_apps()
    {
        let dir = temp_config_dir("impulses-and-v1");
        let file_path = dir.join(STORAGE_FILE_NAME);
        let t0 = 10 * DAY_MS;

        // Seed v1 schema and confirm clean migration to v2.
        let bucket_start = FocusEngine::bucket_start(t0);
        let v1_json = serde_json::json!({
            "version": 1,
            "buckets": [{ "startMs": bucket_start, "count": 3 }]
        });
        fs::write(&file_path, serde_json::to_vec(&v1_json).expect("v1 json")).expect("write v1");

        let handle = FocusSwitchHandle::initialize_at(&dir, t0);
        let snap = handle.snapshot(t0).data.expect("migrated v1 snapshot");
        assert_eq!(snap.last_day_switches, 3);
        assert_eq!(snap.rest_crescents, 1);

        // Observe ephemeral recent apps in RAM.
        let slack = FocusTarget {
            id: 1,
            is_unfocus: false,
            app_name: Some("Slack".to_owned()),
        };
        let safari = FocusTarget {
            id: 2,
            is_unfocus: false,
            app_name: Some("Safari".to_owned()),
        };
        handle.observe(FocusObserveInput {
            now_ms: t0 + 2_000,
            focus: Some(Some(&slack)),
            idle_seconds: Some(0),
            work_minutes: 20,
            overlay_active: false,
            whisper_allowed: false,
        });
        handle.observe(FocusObserveInput {
            now_ms: t0 + 4_000,
            focus: Some(Some(&safari)),
            idle_seconds: Some(0),
            work_minutes: 20,
            overlay_active: false,
            whisper_allowed: false,
        });

        let summary = handle
            .add_parked_impulse("  Check\nflight\x07 ".to_owned(), t0 + 5_000)
            .expect("add impulse");
        assert_eq!(summary.recent_apps, vec!["Safari", "Slack"]);
        assert_eq!(summary.parked_impulses.len(), 1);
        assert_eq!(summary.parked_impulses[0].text, "Check flight");

        // Verify 140-char cap and 20-item cap.
        let long_text = "x".repeat(200);
        let long_summary = handle
            .add_parked_impulse(long_text, t0 + 6_000)
            .expect("add long impulse");
        assert_eq!(long_summary.parked_impulses[1].text.chars().count(), 140);

        for i in 0..22_u64 {
            handle
                .add_parked_impulse(format!("item {i}"), t0 + 7_000 + i)
                .expect("add extra impulse");
        }
        let capped = handle.snapshot(t0 + 8_000).data.expect("capped");
        assert_eq!(capped.parked_impulses.len(), 20);

        // Raw JSON on disk must be v2 and must never contain ephemeral Slack/Safari app names.
        drop(handle);
        let raw_json = fs::read_to_string(&file_path).expect("read v2 json");
        let parsed_raw: Value = serde_json::from_str(&raw_json).expect("valid v2 json");
        assert_eq!(parsed_raw["version"], 2);
        assert!(!raw_json.contains("Slack"));
        assert!(!raw_json.contains("Safari"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn persistence_roundtrip_and_corrupt_file_recovery() {
        let dir = temp_config_dir("roundtrip");
        let t0 = 10 * DAY_MS;

        let ext = |id: u64| FocusTarget {
            id,
            is_unfocus: false,
            app_name: None,
        };
        {
            let handle = FocusSwitchHandle::initialize_at(&dir, t0);
            handle.observe(FocusObserveInput {
                now_ms: t0,
                focus: Some(Some(&ext(1))),
                idle_seconds: Some(0),
                work_minutes: 20,
                overlay_active: false,
                whisper_allowed: false,
            });
            handle.observe(FocusObserveInput {
                now_ms: t0 + 2_000,
                focus: Some(Some(&ext(2))),
                idle_seconds: Some(0),
                work_minutes: 20,
                overlay_active: false,
                whisper_allowed: false,
            });
            // Switch-only ticks before 30s throttle must not flush yet.
            assert!(!dir.join(STORAGE_FILE_NAME).exists());
            handle.observe(FocusObserveInput {
                now_ms: t0 + WRITE_THROTTLE_MS + 2_000,
                focus: Some(Some(&ext(3))),
                idle_seconds: Some(0),
                work_minutes: 20,
                overlay_active: false,
                whisper_allowed: false,
            });
        }

        let reloaded = FocusSwitchHandle::initialize_at(&dir, t0 + WRITE_THROTTLE_MS + 5_000);
        let snap = reloaded.snapshot(t0 + WRITE_THROTTLE_MS + 5_000);
        assert_eq!(snap.data.expect("loaded").last_day_switches, 2);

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

    #[test]
    fn v2_rejects_unknown_fields_and_flushes_user_mutations_and_earned_blocks_immediately() {
        let dir = temp_config_dir("v2-strict-and-flush");
        let file_path = dir.join(STORAGE_FILE_NAME);
        let t0 = 10 * DAY_MS;

        let handle = FocusSwitchHandle::initialize_at(&dir, t0);
        let summary = handle
            .save_preferences(
                FocusPreferencesInput {
                    daily_goal_blocks: 3,
                    drift_whisper_enabled: false,
                    anchor_task: "Draft spec".to_owned(),
                    anchor_apps: vec!["VS Code".to_owned()],
                    tz_offset_minutes: 60,
                    day_start_hour: 4,
                },
                t0,
            )
            .expect("save prefs flushes immediately");
        assert_eq!(summary.daily_goal_blocks, 3);
        assert!(file_path.exists());

        // Earn 1 block immediately after save (within <30s throttle via 30s steps over 20m -> test immediate flush right after earning block).
        let vscode = FocusTarget {
            id: 1,
            is_unfocus: false,
            app_name: Some("VS Code".to_owned()),
        };
        for step in 0..=40_u64 {
            handle.observe(FocusObserveInput {
                now_ms: t0 + step * 30_000,
                focus: Some(Some(&vscode)),
                idle_seconds: Some(0),
                work_minutes: 20,
                overlay_active: false,
                whisper_allowed: false,
            });
        }
        // Remove and clear impulses flush synchronously too.
        let added = handle
            .add_parked_impulse("One".to_owned(), t0 + 1_300_000)
            .expect("add");
        let removed = handle
            .remove_parked_impulse(added.parked_impulses[0].id, t0 + 1_301_000)
            .expect("remove");
        assert!(removed.parked_impulses.is_empty());

        drop(handle);
        let reloaded = FocusSwitchHandle::initialize_at(&dir, t0 + 1_302_000);
        let snap = reloaded.snapshot(t0 + 1_302_000).data.expect("reloaded");
        assert_eq!(snap.today_blocks, 1);
        assert_eq!(snap.anchor_task, "Draft spec");
        assert_eq!(snap.anchor_apps, vec!["VS Code"]);
        drop(reloaded);

        // Unknown field inside v2 inner preferences must be rejected as Invalid.
        let mut bad_json: Value =
            serde_json::from_slice(&fs::read(&file_path).expect("read")).expect("json");
        bad_json["preferences"]["unexpected"] = Value::Bool(true);
        fs::write(
            &file_path,
            serde_json::to_vec(&bad_json).expect("write bad"),
        )
        .expect("write");

        let invalid = FocusSwitchHandle::initialize_at(&dir, t0 + 1_303_000);
        assert_eq!(
            invalid.diagnostics().category,
            Some(StorageFailureCategory::Invalid)
        );
        assert!(invalid
            .add_parked_impulse("x".into(), t0 + 1_304_000)
            .is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn start_new_recovers_without_deadlock_when_invalid_file_was_externally_repaired() {
        let dir = temp_config_dir("external-repair");
        let file_path = dir.join(STORAGE_FILE_NAME);
        let t0 = 10 * DAY_MS;

        fs::write(&file_path, b"{corrupt json").expect("write corrupt");
        let handle = FocusSwitchHandle::initialize_at(&dir, t0);
        assert_eq!(
            handle.diagnostics().category,
            Some(StorageFailureCategory::Invalid)
        );

        // Externally replace the corrupt file with valid v1/v2 JSON before start_new runs.
        let repaired = serde_json::json!({
            "version": 1,
            "buckets": [{ "startMs": FocusEngine::bucket_start(t0), "count": 5 }]
        });
        fs::write(&file_path, serde_json::to_vec(&repaired).expect("repaired")).expect("write");

        let health = handle
            .start_new(t0 + 1_000)
            .expect("start_new loads repaired file without deadlocking");
        assert_eq!(health, StorageLoadHealth::available());
        assert_eq!(
            handle
                .snapshot(t0 + 1_000)
                .data
                .expect("repaired")
                .last_day_switches,
            5
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn persisted_in_progress_block_rolls_over_when_save_preferences_runs_next_day() {
        let dir = temp_config_dir("rollover-save-prefs");
        let day10 = 10 * DAY_MS;

        {
            let handle = FocusSwitchHandle::initialize_at(&dir, day10);
            let vscode = FocusTarget {
                id: 1,
                is_unfocus: false,
                app_name: Some("VS Code".to_owned()),
            };
            for step in 0..=20_u64 {
                handle.observe(FocusObserveInput {
                    now_ms: day10 + step * 30_000,
                    focus: Some(Some(&vscode)),
                    idle_seconds: Some(0),
                    work_minutes: 20,
                    overlay_active: false,
                    whisper_allowed: false,
                });
            }
            assert_eq!(
                handle
                    .snapshot(day10 + 600_000)
                    .data
                    .expect("day10")
                    .in_progress_seconds,
                10 * 60
            );
        }

        // Reload on day 11 and call save_preferences before any observe() tick.
        let day11 = 11 * DAY_MS + 60_000;
        let reloaded = FocusSwitchHandle::initialize_at(&dir, day11);
        let summary = reloaded
            .save_preferences(
                FocusPreferencesInput {
                    daily_goal_blocks: 4,
                    drift_whisper_enabled: true,
                    anchor_task: "Fresh day".to_owned(),
                    anchor_apps: vec!["VS Code".to_owned()],
                    tz_offset_minutes: 0,
                    day_start_hour: 0,
                },
                day11,
            )
            .expect("save preferences");
        assert_eq!(summary.in_progress_seconds, 0);

        let _ = fs::remove_dir_all(&dir);
    }
}
