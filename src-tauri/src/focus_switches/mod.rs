//! Local-only, observe-only ADHD Focus Horizon engine, storage, and commands.
//!
//! Tracks live focus stability, block progress, Rest Crescents, working-memory
//! anchors, and parked impulses. Observed third-party `app_name` values remain
//! strictly ephemeral in RAM and are never persisted to disk.

mod engine;
mod storage;

pub(crate) use engine::{
    BreakReturnAnchor, DriftWhisperTrigger, FocusObserveInput, FocusPreferencesInput,
    FocusSwitchSummary,
};
#[allow(unused_imports)] // Exported as part of crate::focus_switches contract.
pub(crate) use engine::{FocusLiveState, ParkedImpulse};

use crate::{
    authorize_main_caller,
    storage_recovery::{
        LoadFailure, LocalSnapshot, StorageDiagnostic, StorageFailureCategory, StorageLoadHealth,
    },
};
use engine::FocusEngine;
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use storage::{
    load_runtime, reset_invalid_storage, snapshot_from_engine, FocusSwitchRuntime,
    FocusSwitchStorageState, PersistenceMessage, STORAGE_FILE_NAME,
};
use tauri::{State, WebviewWindow};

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

    pub(crate) fn initialize_at(config_dir: &Path, now_ms: u64) -> Self {
        let path = config_dir.join(STORAGE_FILE_NAME);
        let state = match load_runtime(&path, now_ms) {
            Ok(runtime) => FocusSwitchStorageState::Available(Box::new(runtime)),
            Err(failure) => FocusSwitchStorageState::Unavailable(failure),
        };
        Self {
            inner: Arc::new(Mutex::new(state)),
            path: Arc::new(path),
            recovery: Arc::new(Mutex::new(())),
        }
    }

    pub(crate) fn observe(&self, input: FocusObserveInput<'_>) -> Option<DriftWhisperTrigger> {
        let Ok(mut storage) = self.inner.lock() else {
            return None;
        };
        let FocusSwitchStorageState::Available(runtime) = &mut *storage else {
            return None;
        };
        let outcome = runtime.engine.observe(input);
        if outcome.immediate_flush || runtime.engine.should_flush(input.now_ms) {
            let snapshot = snapshot_from_engine(&runtime.engine);
            runtime.engine.dirty = false;
            runtime.engine.last_persisted_ms = Some(input.now_ms);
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
        outcome.trigger
    }

    pub(crate) fn return_anchor_payload(&self) -> Option<BreakReturnAnchor> {
        let Ok(storage) = self.inner.lock() else {
            return None;
        };
        match &*storage {
            FocusSwitchStorageState::Available(runtime) => runtime.engine.return_anchor_payload(),
            FocusSwitchStorageState::Unavailable(_) => None,
        }
    }

    pub(crate) fn snapshot(&self, now_ms: u64) -> LocalSnapshot<FocusSwitchSummary> {
        let Ok(storage) = self.inner.lock() else {
            return LocalSnapshot::unavailable(StorageFailureCategory::Read);
        };
        match &*storage {
            FocusSwitchStorageState::Available(runtime) => {
                LocalSnapshot::available(runtime.engine.summary(now_ms))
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
                runtime.engine.range_counts(boundaries, now_ms)
            }
            FocusSwitchStorageState::Unavailable(failure) => Err(failure.technical_error.clone()),
        }
    }

    pub(crate) fn block_range_counts(
        &self,
        boundaries: &[u64],
        now_ms: u64,
    ) -> Result<Vec<u32>, String> {
        let storage = self
            .inner
            .lock()
            .map_err(|_| "focus switch tracker lock is poisoned".to_owned())?;
        match &*storage {
            FocusSwitchStorageState::Available(runtime) => {
                runtime.engine.block_range_counts(boundaries, now_ms)
            }
            FocusSwitchStorageState::Unavailable(failure) => Err(failure.technical_error.clone()),
        }
    }

    pub(crate) fn save_preferences(
        &self,
        preferences: FocusPreferencesInput,
        now_ms: u64,
    ) -> Result<FocusSwitchSummary, String> {
        self.mutate_and_flush(now_ms, |engine| {
            engine.save_preferences(preferences, now_ms);
            Ok(())
        })
    }

    pub(crate) fn snooze_whisper(
        &self,
        minutes: Option<u32>,
        now_ms: u64,
    ) -> Result<FocusSwitchSummary, String> {
        self.mutate_and_flush(now_ms, |engine| {
            engine.snooze_whisper(minutes, now_ms);
            Ok(())
        })
    }

    pub(crate) fn add_parked_impulse(
        &self,
        text: String,
        now_ms: u64,
    ) -> Result<FocusSwitchSummary, String> {
        self.mutate_and_flush(now_ms, |engine| engine.add_parked_impulse(text, now_ms))
    }

    pub(crate) fn remove_parked_impulse(
        &self,
        id: u64,
        now_ms: u64,
    ) -> Result<FocusSwitchSummary, String> {
        self.mutate_and_flush(now_ms, |engine| {
            engine.remove_parked_impulse(id);
            Ok(())
        })
    }

    pub(crate) fn clear_parked_impulses(&self, now_ms: u64) -> Result<FocusSwitchSummary, String> {
        self.mutate_and_flush(now_ms, |engine| {
            engine.clear_parked_impulses();
            Ok(())
        })
    }

    fn mutate_and_flush(
        &self,
        now_ms: u64,
        mutate: impl FnOnce(&mut FocusEngine) -> Result<(), String>,
    ) -> Result<FocusSwitchSummary, String> {
        let mut storage = self
            .inner
            .lock()
            .map_err(|_| "focus switch tracker lock is poisoned".to_owned())?;
        let runtime = match &mut *storage {
            FocusSwitchStorageState::Available(runtime) => runtime,
            FocusSwitchStorageState::Unavailable(failure) => {
                return Err(failure.technical_error.clone());
            }
        };
        let mut candidate = runtime.engine.clone();
        mutate(&mut candidate)?;
        let payload = snapshot_from_engine(&candidate);
        flush_sync(runtime, payload)?;
        candidate.dirty = false;
        candidate.last_persisted_ms = Some(now_ms);
        runtime.engine = candidate;
        Ok(runtime.engine.summary(now_ms))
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
        self.retry_load_locked(now_ms)
    }

    fn retry_load_locked(&self, now_ms: u64) -> StorageLoadHealth {
        match load_runtime(&self.path, now_ms) {
            Ok(runtime) => {
                if let Ok(mut storage) = self.inner.lock() {
                    *storage = FocusSwitchStorageState::Available(Box::new(runtime));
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

        let Some(runtime) = reset_invalid_storage(&self.path, now_ms)? else {
            return Ok(self.retry_load_locked(now_ms));
        };
        if let Ok(mut storage) = self.inner.lock() {
            *storage = FocusSwitchStorageState::Available(Box::new(runtime));
        }
        Ok(StorageLoadHealth::available())
    }

    fn is_available(&self) -> bool {
        self.inner
            .lock()
            .is_ok_and(|storage| matches!(*storage, FocusSwitchStorageState::Available(_)))
    }
}

fn flush_sync(
    runtime: &FocusSwitchRuntime,
    payload: storage::PersistedFocusSwitches,
) -> Result<(), String> {
    let (reply_tx, reply_rx) = mpsc::channel();
    runtime
        .persistence
        .sender
        .send(PersistenceMessage::FlushSync(payload, reply_tx))
        .map_err(|_| "focus switch persistence worker is unavailable".to_owned())?;
    reply_rx
        .recv()
        .map_err(|_| "focus switch persistence worker stopped".to_owned())?
        .map_err(|error| format!("could not persist focus switch state: {error}"))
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
pub(crate) fn get_focus_block_range(
    window: WebviewWindow,
    boundaries: Vec<u64>,
    focus_switches: State<'_, FocusSwitchHandle>,
) -> Result<Vec<u32>, String> {
    authorize_main_caller(window.label())?;
    focus_switches.block_range_counts(&boundaries, epoch_ms(SystemTime::now()))
}

#[tauri::command]
pub(crate) fn save_focus_preferences(
    window: WebviewWindow,
    preferences: FocusPreferencesInput,
    focus_switches: State<'_, FocusSwitchHandle>,
) -> Result<FocusSwitchSummary, String> {
    authorize_main_caller(window.label())?;
    focus_switches.save_preferences(preferences, epoch_ms(SystemTime::now()))
}

#[tauri::command]
pub(crate) fn snooze_focus_whisper(
    window: WebviewWindow,
    minutes: Option<u32>,
    focus_switches: State<'_, FocusSwitchHandle>,
) -> Result<FocusSwitchSummary, String> {
    authorize_main_caller(window.label())?;
    focus_switches.snooze_whisper(minutes, epoch_ms(SystemTime::now()))
}

#[tauri::command]
pub(crate) fn add_parked_impulse(
    window: WebviewWindow,
    text: String,
    focus_switches: State<'_, FocusSwitchHandle>,
) -> Result<FocusSwitchSummary, String> {
    authorize_main_caller(window.label())?;
    focus_switches.add_parked_impulse(text, epoch_ms(SystemTime::now()))
}

#[tauri::command]
pub(crate) fn remove_parked_impulse(
    window: WebviewWindow,
    id: u64,
    focus_switches: State<'_, FocusSwitchHandle>,
) -> Result<FocusSwitchSummary, String> {
    authorize_main_caller(window.label())?;
    focus_switches.remove_parked_impulse(id, epoch_ms(SystemTime::now()))
}

#[tauri::command]
pub(crate) fn clear_parked_impulses(
    window: WebviewWindow,
    focus_switches: State<'_, FocusSwitchHandle>,
) -> Result<FocusSwitchSummary, String> {
    authorize_main_caller(window.label())?;
    focus_switches.clear_parked_impulses(epoch_ms(SystemTime::now()))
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
