//! Pure clock-injected ADHD Focus Horizon state machine.
//!
//! Tracks live focus stability, block progress, Rest Crescents, anchored apps,
//! working-memory anchor targets, and parked impulses without touching OS I/O or
//! the reminder timer.

use crate::{
    activity::AFK_THRESHOLD_SECONDS,
    probes::{sanitize_app_name, FocusTarget},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

pub(crate) const MILLIS_PER_SECOND: u64 = 1_000;
pub(crate) const DAY_SECONDS: u64 = 24 * 60 * 60;
pub(crate) const DAY_MS: u64 = DAY_SECONDS * MILLIS_PER_SECOND;
pub(crate) const WEEK_SECONDS: u64 = 7 * DAY_SECONDS;
/// Keep at least ninety days of focus-switch buckets and daily blocks.
pub(crate) const RETENTION_SECONDS: u64 = 90 * DAY_SECONDS;
pub(crate) const RETENTION_MS: u64 = RETENTION_SECONDS * MILLIS_PER_SECOND;
pub(crate) const DAILY_BLOCKS_RETENTION_DAYS: i64 = 92;
/// 15-minute buckets align with every timezone offset (including :30 and :45)
/// as well as History hourly/daily boundaries while capping 90-day storage to
/// at most 8,640 entries.
pub(crate) const BUCKET_MS: u64 = 15 * 60 * MILLIS_PER_SECOND;
/// A wall-clock jump larger than 60 seconds (e.g. suspend/resume) breaks
/// continuity so the next sample establishes a fresh baseline.
pub(crate) const MAX_CONTINUITY_GAP_MS: u64 = 60 * MILLIS_PER_SECOND;
pub(crate) const MAX_RANGE_BUCKETS: usize = 1_024;
pub(crate) const DEFAULT_WORK_MINUTES: u64 = 20;
pub(crate) const MAX_BLOCK_WORK_MINUTES: u64 = 25;
pub(crate) const DEFAULT_DAILY_GOAL_BLOCKS: u32 = 4;
pub(crate) const MAX_DAILY_GOAL_BLOCKS: u32 = 8;
pub(crate) const INITIAL_REST_CRESCENTS: u8 = 1;
pub(crate) const MAX_REST_CRESCENTS: u8 = 2;
pub(crate) const OFF_ANCHOR_GRACE_MS: u64 = 20 * MILLIS_PER_SECOND;
pub(crate) const SWITCH_WINDOW_MS: u64 = 3 * 60 * MILLIS_PER_SECOND;
pub(crate) const ANCHORED_SWITCH_THRESHOLD: usize = 6;
pub(crate) const UNANCHORED_SWITCH_THRESHOLD: usize = 8;
pub(crate) const DRIFT_WHISPER_THRESHOLD_MS: u64 = 3 * 60 * MILLIS_PER_SECOND;
pub(crate) const WHISPER_COOLDOWN_MS: u64 = 20 * 60 * MILLIS_PER_SECOND;
pub(crate) const MAX_RECENT_APPS: usize = 6;
pub(crate) const MAX_DRIFT_APPS: usize = 2;
pub(crate) const MAX_PARKED_IMPULSES: usize = 20;
pub(crate) const MAX_IMPULSE_CHARS: usize = 140;
pub(crate) const MAX_ANCHOR_TASK_CHARS: usize = 80;
pub(crate) const MAX_ANCHOR_APPS: usize = 4;
pub(crate) const MIN_TZ_OFFSET_MINUTES: i32 = -720;
pub(crate) const MAX_TZ_OFFSET_MINUTES: i32 = 840;
pub(crate) const WRITE_THROTTLE_MS: u64 = 30 * MILLIS_PER_SECOND;

#[derive(Debug, Clone, Copy)]
pub(crate) struct FocusObserveInput<'a> {
    pub(crate) now_ms: u64,
    pub(crate) focus: Option<Option<&'a FocusTarget>>,
    pub(crate) idle_seconds: Option<u64>,
    pub(crate) work_minutes: u64,
    pub(crate) overlay_active: bool,
    pub(crate) whisper_allowed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DriftWhisperTrigger {
    pub(crate) target_label: String,
    pub(crate) minutes_left: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BreakReturnAnchor {
    pub(crate) label: Option<String>,
    pub(crate) parked_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum FocusLiveState {
    Steady,
    Drifting,
    Held,
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ParkedImpulse {
    pub(crate) id: u64,
    pub(crate) text: String,
    pub(crate) created_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FocusPreferencesInput {
    pub(crate) daily_goal_blocks: u32,
    pub(crate) drift_whisper_enabled: bool,
    pub(crate) anchor_task: String,
    pub(crate) anchor_apps: Vec<String>,
    pub(crate) tz_offset_minutes: i32,
    pub(crate) day_start_hour: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FocusSwitchSummary {
    pub(crate) window_label: String,
    pub(crate) window_seconds: u64,
    pub(crate) last_day_switches: u64,
    pub(crate) last_week_switches: u64,
    pub(crate) probe_available: bool,
    pub(crate) focus_state: FocusLiveState,
    pub(crate) current_app: Option<String>,
    pub(crate) recent_apps: Vec<String>,
    pub(crate) drift_apps: Vec<String>,
    pub(crate) in_progress_seconds: u64,
    pub(crate) block_target_seconds: u64,
    pub(crate) today_blocks: u32,
    pub(crate) daily_goal_blocks: u32,
    pub(crate) streak_days: u32,
    pub(crate) rest_crescents: u8,
    pub(crate) drift_whisper_enabled: bool,
    pub(crate) whisper_snoozed_until_ms: Option<u64>,
    pub(crate) anchor_task: String,
    pub(crate) anchor_apps: Vec<String>,
    pub(crate) parked_impulses: Vec<ParkedImpulse>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FocusPreferences {
    pub(super) daily_goal_blocks: u32,
    pub(super) drift_whisper_enabled: bool,
    pub(super) anchor_task: String,
    pub(super) anchor_apps: Vec<String>,
    pub(super) tz_offset_minutes: i32,
    pub(super) day_start_hour: u8,
}

impl Default for FocusPreferences {
    fn default() -> Self {
        Self {
            daily_goal_blocks: DEFAULT_DAILY_GOAL_BLOCKS,
            drift_whisper_enabled: true,
            anchor_task: String::new(),
            anchor_apps: Vec::new(),
            tz_offset_minutes: 0,
            day_start_hour: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct ObserveOutcome {
    pub(super) trigger: Option<DriftWhisperTrigger>,
    pub(super) immediate_flush: bool,
}

#[derive(Debug, Clone)]
pub(super) struct FocusEngine {
    pub(super) buckets: BTreeMap<u64, u32>,
    pub(super) daily_blocks: BTreeMap<i64, u32>,
    pub(super) current_streak_days: u32,
    pub(super) rest_crescents: u8,
    pub(super) last_goal_met_day: Option<i64>,
    pub(super) active_day_index: Option<i64>,
    pub(super) in_progress_block_ms: u64,
    pub(super) preferences: FocusPreferences,
    pub(super) whisper_snoozed_until_ms: Option<u64>,
    pub(super) parked_impulses: Vec<ParkedImpulse>,
    pub(super) next_impulse_id: u64,
    pub(super) last_target: Option<u64>,
    pub(super) last_observed_ms: Option<u64>,
    pub(super) probe_available: bool,
    pub(super) focus_state: FocusLiveState,
    pub(super) current_app: Option<String>,
    pub(super) recent_apps: Vec<String>,
    pub(super) recent_off_anchor_apps: Vec<String>,
    pub(super) recent_switch_timestamps_ms: VecDeque<u64>,
    pub(super) off_anchor_dwell_ms: u64,
    pub(super) continuous_drift_ms: u64,
    pub(super) last_whisper_at_ms: Option<u64>,
    pub(super) last_work_minutes: u64,
    pub(super) last_persisted_ms: Option<u64>,
    pub(super) dirty: bool,
}

impl Default for FocusEngine {
    fn default() -> Self {
        Self {
            buckets: BTreeMap::new(),
            daily_blocks: BTreeMap::new(),
            current_streak_days: 0,
            rest_crescents: INITIAL_REST_CRESCENTS,
            last_goal_met_day: None,
            active_day_index: None,
            in_progress_block_ms: 0,
            preferences: FocusPreferences::default(),
            whisper_snoozed_until_ms: None,
            parked_impulses: Vec::new(),
            next_impulse_id: 1,
            last_target: None,
            last_observed_ms: None,
            probe_available: false,
            focus_state: FocusLiveState::Idle,
            current_app: None,
            recent_apps: Vec::new(),
            recent_off_anchor_apps: Vec::new(),
            recent_switch_timestamps_ms: VecDeque::new(),
            off_anchor_dwell_ms: 0,
            continuous_drift_ms: 0,
            last_whisper_at_ms: None,
            last_work_minutes: DEFAULT_WORK_MINUTES,
            last_persisted_ms: None,
            dirty: false,
        }
    }
}

pub(super) fn day_index(now_ms: u64, tz_offset_minutes: i32, day_start_hour: u8) -> i64 {
    let shifted_ms = (now_ms as i128)
        + (i128::from(tz_offset_minutes.clamp(MIN_TZ_OFFSET_MINUTES, MAX_TZ_OFFSET_MINUTES))
            * 60_000)
        - (i128::from(day_start_hour.min(23)) * 3_600_000);
    shifted_ms.div_euclid(i128::from(DAY_MS)) as i64
}

/// Sanitize user-entered single-line text: collapse whitespace (including newlines
/// and Unicode line/paragraph separators) to single ASCII spaces, strip control
/// characters, trim outer whitespace, and cap at `max_chars` scalar values.
pub(super) fn sanitize_single_line_text(raw: &str, max_chars: usize) -> Option<String> {
    if max_chars == 0 {
        return None;
    }
    let mut out = String::new();
    let mut char_count = 0usize;
    let mut pending_space = false;

    for ch in raw.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if ch.is_control() {
            continue;
        }
        if pending_space {
            if char_count + 1 >= max_chars {
                break;
            }
            out.push(' ');
            char_count += 1;
            pending_space = false;
        }
        if char_count >= max_chars {
            break;
        }
        out.push(ch);
        char_count += 1;
    }

    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

pub(super) fn sanitize_anchor_apps(apps: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in apps {
        let Some(clean) = sanitize_app_name(raw) else {
            continue;
        };
        if out
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&clean))
        {
            continue;
        }
        out.push(clean);
        if out.len() >= MAX_ANCHOR_APPS {
            break;
        }
    }
    out
}

pub(super) fn sanitize_preferences(input: FocusPreferencesInput) -> FocusPreferences {
    FocusPreferences {
        daily_goal_blocks: input.daily_goal_blocks.clamp(1, MAX_DAILY_GOAL_BLOCKS),
        drift_whisper_enabled: input.drift_whisper_enabled,
        anchor_task: sanitize_single_line_text(&input.anchor_task, MAX_ANCHOR_TASK_CHARS)
            .unwrap_or_default(),
        anchor_apps: sanitize_anchor_apps(&input.anchor_apps),
        tz_offset_minutes: input
            .tz_offset_minutes
            .clamp(MIN_TZ_OFFSET_MINUTES, MAX_TZ_OFFSET_MINUTES),
        day_start_hour: input.day_start_hour.min(23),
    }
}

impl FocusEngine {
    pub(super) fn bucket_start(at_ms: u64) -> u64 {
        (at_ms / BUCKET_MS) * BUCKET_MS
    }

    pub(super) fn prune(&mut self, now_ms: u64) {
        let bucket_cutoff = Self::bucket_start(now_ms.saturating_sub(RETENTION_MS));
        self.buckets
            .retain(|&start_ms, &mut count| start_ms >= bucket_cutoff && count > 0);
        let today = self.today_index(now_ms);
        self.prune_daily_blocks(today);
    }

    fn prune_daily_blocks(&mut self, today: i64) {
        let day_cutoff = today.saturating_sub(DAILY_BLOCKS_RETENTION_DAYS);
        self.daily_blocks
            .retain(|&day, &mut blocks| day >= day_cutoff && blocks > 0);
    }

    fn today_index(&self, now_ms: u64) -> i64 {
        day_index(
            now_ms,
            self.preferences.tz_offset_minutes,
            self.preferences.day_start_hour,
        )
    }

    fn block_target_ms(&self) -> u64 {
        self.last_work_minutes.clamp(1, MAX_BLOCK_WORK_MINUTES) * 60 * MILLIS_PER_SECOND
    }

    fn is_anchored_app(&self, app_name: &str) -> bool {
        self.preferences
            .anchor_apps
            .iter()
            .any(|anchor| anchor.eq_ignore_ascii_case(app_name))
    }

    fn sample_delta_and_rollover(&mut self, now_ms: u64, work_minutes: u64) -> u64 {
        self.last_work_minutes = work_minutes.clamp(1, MAX_BLOCK_WORK_MINUTES);
        let today = self.today_index(now_ms);
        let prev = self.last_observed_ms;
        self.last_observed_ms = Some(now_ms);

        let Some(prev_ms) = prev else {
            self.rollover_day_forward(today);
            return 0;
        };
        if now_ms < prev_ms {
            self.reset_discontinuity_state();
            return 0;
        }
        self.rollover_day_forward(today);
        let gap = now_ms - prev_ms;
        if gap > MAX_CONTINUITY_GAP_MS {
            self.reset_discontinuity_state();
            return 0;
        }
        gap
    }

    fn reset_discontinuity_state(&mut self) {
        self.last_target = None;
        self.continuous_drift_ms = 0;
        self.off_anchor_dwell_ms = 0;
        self.recent_off_anchor_apps.clear();
    }

    fn rollover_day_forward(&mut self, today: i64) {
        if self.active_day_index.is_some_and(|active| today > active) {
            self.in_progress_block_ms = 0;
        }
        if self.active_day_index.is_none_or(|active| today > active) {
            self.active_day_index = Some(today);
        }
    }

    fn enter_hold(&mut self, reset_baseline: bool) {
        if reset_baseline {
            self.last_target = None;
        }
        self.focus_state = FocusLiveState::Held;
        self.current_app = None;
        self.recent_off_anchor_apps.clear();
        self.off_anchor_dwell_ms = 0;
        self.continuous_drift_ms = 0;
    }

    pub(super) fn observe(&mut self, input: FocusObserveInput<'_>) -> ObserveOutcome {
        let delta_ms = self.sample_delta_and_rollover(input.now_ms, input.work_minutes);
        let Some(target_opt) = input.focus else {
            self.probe_available = false;
            self.enter_hold(true);
            return ObserveOutcome {
                trigger: None,
                immediate_flush: false,
            };
        };

        self.probe_available = true;
        if input
            .idle_seconds
            .is_some_and(|secs| secs >= AFK_THRESHOLD_SECONDS)
        {
            self.enter_hold(true);
            return ObserveOutcome {
                trigger: None,
                immediate_flush: false,
            };
        }
        if input.overlay_active {
            self.enter_hold(false);
            return ObserveOutcome {
                trigger: None,
                immediate_flush: false,
            };
        }
        let Some(target) = target_opt else {
            self.enter_hold(false);
            return ObserveOutcome {
                trigger: None,
                immediate_flush: false,
            };
        };
        if target.is_unfocus {
            self.enter_hold(false);
            return ObserveOutcome {
                trigger: None,
                immediate_flush: false,
            };
        }

        self.observe_external_window(input, target, delta_ms)
    }

    fn observe_external_window(
        &mut self,
        input: FocusObserveInput<'_>,
        target: &FocusTarget,
        delta_ms: u64,
    ) -> ObserveOutcome {
        let app_name = target.app_name.as_deref().and_then(sanitize_app_name);
        self.current_app = app_name.clone();
        if self.last_target.is_some_and(|prev_id| prev_id != target.id) {
            self.record_switch(input.now_ms);
        }
        self.last_target = Some(target.id);
        self.recent_switch_timestamps_ms
            .retain(|&ts| ts <= input.now_ms && input.now_ms - ts <= SWITCH_WINDOW_MS);

        if let Some(ref name) = app_name {
            push_unique_capped(&mut self.recent_apps, name, MAX_RECENT_APPS, true);
        }

        if self.is_drifting(app_name.as_deref(), delta_ms) {
            let trigger = self.handle_drifting_tick(
                input.now_ms,
                delta_ms,
                app_name.as_deref(),
                input.whisper_allowed,
            );
            ObserveOutcome {
                trigger,
                immediate_flush: false,
            }
        } else {
            let immediate_flush = self.handle_steady_tick(input.now_ms, delta_ms);
            ObserveOutcome {
                trigger: None,
                immediate_flush,
            }
        }
    }

    fn record_switch(&mut self, now_ms: u64) {
        let key = Self::bucket_start(now_ms);
        let entry = self.buckets.entry(key).or_insert(0);
        *entry = entry.saturating_add(1);
        self.prune(now_ms);
        self.recent_switch_timestamps_ms.push_back(now_ms);
        self.dirty = true;
    }

    fn is_drifting(&mut self, app_name: Option<&str>, delta_ms: u64) -> bool {
        let has_app_anchors = !self.preferences.anchor_apps.is_empty();
        let has_app_name = app_name.is_some();
        let in_anchored_app =
            has_app_anchors && app_name.is_some_and(|name| self.is_anchored_app(name));

        if has_app_anchors && has_app_name && !in_anchored_app {
            self.off_anchor_dwell_ms = self.off_anchor_dwell_ms.saturating_add(delta_ms);
        } else {
            self.off_anchor_dwell_ms = 0;
        }

        let switches_last_3m = self.recent_switch_timestamps_ms.len();
        if has_app_anchors && has_app_name {
            self.off_anchor_dwell_ms >= OFF_ANCHOR_GRACE_MS
                || switches_last_3m >= ANCHORED_SWITCH_THRESHOLD
        } else {
            switches_last_3m >= UNANCHORED_SWITCH_THRESHOLD
        }
    }

    fn handle_steady_tick(&mut self, now_ms: u64, delta_ms: u64) -> bool {
        self.focus_state = FocusLiveState::Steady;
        self.recent_off_anchor_apps.clear();
        self.continuous_drift_ms = 0;
        if delta_ms == 0 {
            return false;
        }
        self.in_progress_block_ms = self.in_progress_block_ms.saturating_add(delta_ms);
        self.dirty = true;
        let target_ms = self.block_target_ms();
        let mut earned_block = false;
        while self.in_progress_block_ms >= target_ms {
            self.in_progress_block_ms -= target_ms;
            self.award_block(now_ms);
            earned_block = true;
        }
        earned_block
    }

    fn handle_drifting_tick(
        &mut self,
        now_ms: u64,
        delta_ms: u64,
        app_name: Option<&str>,
        whisper_allowed: bool,
    ) -> Option<DriftWhisperTrigger> {
        self.focus_state = FocusLiveState::Drifting;
        if let Some(name) = app_name {
            if !self.is_anchored_app(name) {
                push_unique_capped(
                    &mut self.recent_off_anchor_apps,
                    name,
                    MAX_DRIFT_APPS,
                    false,
                );
            }
        }
        self.continuous_drift_ms = self.continuous_drift_ms.saturating_add(delta_ms);
        self.maybe_emit_whisper(now_ms, delta_ms, whisper_allowed)
    }

    fn maybe_emit_whisper(
        &mut self,
        now_ms: u64,
        delta_ms: u64,
        whisper_allowed: bool,
    ) -> Option<DriftWhisperTrigger> {
        if delta_ms == 0
            || !whisper_allowed
            || !self.preferences.drift_whisper_enabled
            || self.is_whisper_snoozed(now_ms)
            || self.continuous_drift_ms < DRIFT_WHISPER_THRESHOLD_MS
        {
            return None;
        }
        if let Some(last) = self.last_whisper_at_ms {
            if now_ms < last || now_ms - last < WHISPER_COOLDOWN_MS {
                return None;
            }
        }
        self.continuous_drift_ms = 0;
        self.last_whisper_at_ms = Some(now_ms);
        let remaining_ms = self
            .block_target_ms()
            .saturating_sub(self.in_progress_block_ms);
        let minutes_left = u32::try_from(remaining_ms.div_ceil(60_000).max(1)).unwrap_or(u32::MAX);
        Some(DriftWhisperTrigger {
            target_label: self.whisper_target_label(),
            minutes_left,
        })
    }

    fn is_whisper_snoozed(&self, now_ms: u64) -> bool {
        self.whisper_snoozed_until_ms
            .is_some_and(|until| now_ms < until)
    }

    fn whisper_target_label(&self) -> String {
        if !self.preferences.anchor_task.is_empty() {
            self.preferences.anchor_task.clone()
        } else if let Some(first_app) = self.preferences.anchor_apps.first() {
            first_app.clone()
        } else {
            "Focus".to_owned()
        }
    }

    fn award_block(&mut self, now_ms: u64) {
        let today = self
            .active_day_index
            .unwrap_or_else(|| self.today_index(now_ms));
        let entry = self.daily_blocks.entry(today).or_insert(0);
        *entry = entry.saturating_add(1);
        let today_blocks = *entry;
        self.prune_daily_blocks(today);
        if today_blocks >= self.preferences.daily_goal_blocks {
            self.maybe_complete_daily_goal(today);
        }
        self.dirty = true;
    }

    fn maybe_complete_daily_goal(&mut self, today: i64) {
        match self.last_goal_met_day {
            Some(prev) if today <= prev => return,
            Some(prev) => {
                let missed = today - prev - 1;
                if missed == 0 {
                    self.current_streak_days = self.current_streak_days.saturating_add(1);
                } else if missed <= i64::from(self.rest_crescents) {
                    self.rest_crescents -= missed as u8;
                    self.current_streak_days = self.current_streak_days.saturating_add(1);
                } else {
                    self.current_streak_days = 1;
                }
            }
            None => {
                self.current_streak_days = 1;
            }
        }
        self.rest_crescents = self
            .rest_crescents
            .saturating_add(1)
            .min(MAX_REST_CRESCENTS);
        self.last_goal_met_day = Some(today);
    }

    fn effective_streak_days(&self, today: i64) -> u32 {
        let Some(prev) = self.last_goal_met_day else {
            return 0;
        };
        if today <= prev {
            return self.current_streak_days;
        }
        let missed = today - prev - 1;
        if missed <= i64::from(self.rest_crescents) {
            self.current_streak_days
        } else {
            0
        }
    }

    pub(super) fn should_flush(&self, now_ms: u64) -> bool {
        if !self.dirty {
            return false;
        }
        match self.last_persisted_ms {
            Some(last) => now_ms >= last && now_ms - last >= WRITE_THROTTLE_MS,
            None => true,
        }
    }

    pub(super) fn save_preferences(&mut self, input: FocusPreferencesInput, now_ms: u64) {
        self.preferences = sanitize_preferences(input);
        let anchored = self.preferences.anchor_apps.clone();
        self.recent_off_anchor_apps
            .retain(|app| !anchored.iter().any(|a| a.eq_ignore_ascii_case(app)));
        if self
            .current_app
            .as_deref()
            .is_some_and(|app| self.is_anchored_app(app))
        {
            self.off_anchor_dwell_ms = 0;
            self.continuous_drift_ms = 0;
            if self.focus_state == FocusLiveState::Drifting
                && self.recent_switch_timestamps_ms.len() < ANCHORED_SWITCH_THRESHOLD
            {
                self.focus_state = FocusLiveState::Steady;
            }
        }
        let today = self.today_index(now_ms);
        self.rollover_day_forward(today);
        self.active_day_index = Some(today);
        let today_blocks = self.daily_blocks.get(&today).copied().unwrap_or(0);
        if today_blocks >= self.preferences.daily_goal_blocks {
            self.maybe_complete_daily_goal(today);
        }
        self.dirty = true;
    }

    pub(super) fn snooze_whisper(&mut self, minutes: Option<u32>, now_ms: u64) {
        self.whisper_snoozed_until_ms = match minutes {
            Some(mins) if mins > 0 => {
                Some(now_ms.saturating_add(u64::from(mins).saturating_mul(60 * MILLIS_PER_SECOND)))
            }
            _ => None,
        };
        self.dirty = true;
    }

    pub(super) fn add_parked_impulse(&mut self, text: String, now_ms: u64) -> Result<(), String> {
        let clean = sanitize_single_line_text(&text, MAX_IMPULSE_CHARS)
            .ok_or_else(|| "impulse text cannot be empty".to_owned())?;
        let id = self.next_impulse_id.max(1);
        self.next_impulse_id = id.saturating_add(1);
        self.parked_impulses.push(ParkedImpulse {
            id,
            text: clean,
            created_at_ms: now_ms,
        });
        if self.parked_impulses.len() > MAX_PARKED_IMPULSES {
            let overflow = self.parked_impulses.len() - MAX_PARKED_IMPULSES;
            self.parked_impulses.drain(..overflow);
        }
        self.dirty = true;
        Ok(())
    }

    pub(super) fn remove_parked_impulse(&mut self, id: u64) {
        let before = self.parked_impulses.len();
        self.parked_impulses.retain(|item| item.id != id);
        if self.parked_impulses.len() != before {
            self.dirty = true;
        }
    }

    pub(super) fn clear_parked_impulses(&mut self) {
        if !self.parked_impulses.is_empty() {
            self.parked_impulses.clear();
            self.dirty = true;
        }
    }

    pub(super) fn return_anchor_payload(&self) -> Option<BreakReturnAnchor> {
        let apps_label = if self.preferences.anchor_apps.is_empty() {
            None
        } else {
            Some(
                self.preferences
                    .anchor_apps
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        };
        let label = match (
            !self.preferences.anchor_task.is_empty(),
            apps_label.as_deref(),
        ) {
            (true, Some(apps)) => Some(format!("{} · {apps}", self.preferences.anchor_task)),
            (true, None) => Some(self.preferences.anchor_task.clone()),
            (false, Some(apps)) => Some(apps.to_owned()),
            (false, None) => None,
        };
        let parked_count = self.parked_impulses.len();
        if label.is_none() && parked_count == 0 {
            None
        } else {
            Some(BreakReturnAnchor {
                label,
                parked_count,
            })
        }
    }

    pub(super) fn summary(&self, now_ms: u64) -> FocusSwitchSummary {
        let (last_day_switches, last_week_switches) = self.rolling_switch_totals(now_ms);
        let today = self.today_index(now_ms);
        let rolled_over = self.active_day_index.is_some_and(|active| today > active);
        let in_progress_seconds = if rolled_over {
            0
        } else {
            self.in_progress_block_ms / MILLIS_PER_SECOND
        };
        FocusSwitchSummary {
            window_label: "Last 24 hours".to_owned(),
            window_seconds: DAY_SECONDS,
            last_day_switches,
            last_week_switches,
            probe_available: self.probe_available,
            focus_state: if rolled_over {
                FocusLiveState::Idle
            } else {
                self.focus_state
            },
            current_app: if rolled_over {
                None
            } else {
                self.current_app.clone()
            },
            recent_apps: self.recent_apps.clone(),
            drift_apps: if rolled_over {
                Vec::new()
            } else {
                self.recent_off_anchor_apps.clone()
            },
            in_progress_seconds,
            block_target_seconds: self.block_target_ms() / MILLIS_PER_SECOND,
            today_blocks: self.daily_blocks.get(&today).copied().unwrap_or(0),
            daily_goal_blocks: self.preferences.daily_goal_blocks,
            streak_days: self.effective_streak_days(today),
            rest_crescents: self.rest_crescents,
            drift_whisper_enabled: self.preferences.drift_whisper_enabled,
            whisper_snoozed_until_ms: self
                .whisper_snoozed_until_ms
                .filter(|&until| until > now_ms),
            anchor_task: self.preferences.anchor_task.clone(),
            anchor_apps: self.preferences.anchor_apps.clone(),
            parked_impulses: self.parked_impulses.clone(),
        }
    }

    fn rolling_switch_totals(&self, now_ms: u64) -> (u64, u64) {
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
        (last_day_switches, last_week_switches)
    }

    pub(super) fn range_counts(&self, boundaries: &[u64], now_ms: u64) -> Result<Vec<u64>, String> {
        validate_boundaries(boundaries, now_ms)?;
        let mut counts = Vec::with_capacity(boundaries.len() - 1);
        for window in boundaries.windows(2) {
            let sum: u64 = self
                .buckets
                .range(window[0]..window[1])
                .map(|(_, &count)| u64::from(count))
                .sum();
            counts.push(sum);
        }
        Ok(counts)
    }

    pub(super) fn block_range_counts(
        &self,
        boundaries: &[u64],
        now_ms: u64,
    ) -> Result<Vec<u32>, String> {
        validate_boundaries(boundaries, now_ms)?;
        let mut counts = Vec::with_capacity(boundaries.len() - 1);
        for window in boundaries.windows(2) {
            let midpoint = window[0] + (window[1] - window[0]) / 2;
            let day = self.today_index(midpoint);
            counts.push(self.daily_blocks.get(&day).copied().unwrap_or(0));
        }
        Ok(counts)
    }
}

fn push_unique_capped(list: &mut Vec<String>, value: &str, max_len: usize, mru_front: bool) {
    list.retain(|existing| !existing.eq_ignore_ascii_case(value));
    if mru_front {
        list.insert(0, value.to_owned());
        list.truncate(max_len);
    } else {
        list.push(value.to_owned());
        if list.len() > max_len {
            let overflow = list.len() - max_len;
            list.drain(..overflow);
        }
    }
}

pub(super) fn validate_boundaries(boundaries: &[u64], now_ms: u64) -> Result<(), String> {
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
    let max_span_ms = RETENTION_MS.saturating_add(2 * DAY_MS);
    if last.saturating_sub(first) > max_span_ms {
        return Err("focus switch range exceeds retained history span".into());
    }
    let _ = now_ms;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn app_target(id: u64, name: &str) -> FocusTarget {
        FocusTarget {
            id,
            is_unfocus: false,
            app_name: Some(name.to_owned()),
        }
    }

    fn prefs_with_apps(apps: Vec<&str>, daily_goal_blocks: u32) -> FocusPreferencesInput {
        FocusPreferencesInput {
            daily_goal_blocks,
            drift_whisper_enabled: true,
            anchor_task: String::new(),
            anchor_apps: apps.into_iter().map(str::to_owned).collect(),
            tz_offset_minutes: 0,
            day_start_hour: 0,
        }
    }

    fn tick(
        engine: &mut FocusEngine,
        now_ms: u64,
        target: &FocusTarget,
        whisper_allowed: bool,
    ) -> ObserveOutcome {
        engine.observe(FocusObserveInput {
            now_ms,
            focus: Some(Some(target)),
            idle_seconds: Some(0),
            work_minutes: 20,
            overlay_active: false,
            whisper_allowed,
        })
    }

    fn advance_steady(
        engine: &mut FocusEngine,
        start_ms: u64,
        duration_ms: u64,
        step_ms: u64,
        target: &FocusTarget,
    ) -> u64 {
        let mut t = start_ms;
        let end = start_ms + duration_ms;
        while t < end {
            t = (t + step_ms).min(end);
            tick(engine, t, target, true);
        }
        t
    }

    #[test]
    fn quick_lookup_under_20s_stays_steady_and_advances_block() {
        let mut engine = FocusEngine::default();
        let t0 = 10 * DAY_MS;
        engine.save_preferences(prefs_with_apps(vec!["VS Code"], 4), t0);

        let vscode = app_target(1, "VS Code");
        let arc = app_target(2, "Arc");
        tick(&mut engine, t0, &vscode, true);
        let t1 = advance_steady(&mut engine, t0, 14 * 60_000, 2_000, &vscode);
        assert_eq!(engine.summary(t1).in_progress_seconds, 14 * 60);

        // 16s lookup in Arc (2s ticks) stays under 20s grace.
        let t2 = advance_steady(&mut engine, t1, 16_000, 2_000, &arc);
        assert_eq!(engine.summary(t2).focus_state, FocusLiveState::Steady);
        assert_eq!(engine.summary(t2).in_progress_seconds, 14 * 60 + 16);

        // Return to VS Code continues advancing smoothly.
        let t3 = t2 + 2_000;
        tick(&mut engine, t3, &vscode, true);
        let summary = engine.summary(t3);
        assert_eq!(summary.focus_state, FocusLiveState::Steady);
        assert_eq!(summary.in_progress_seconds, 14 * 60 + 18);
    }

    #[test]
    fn sustained_drift_holds_progress_without_reset_and_fires_whisper_at_3m() {
        let mut engine = FocusEngine::default();
        let t0 = 10 * DAY_MS;
        engine.save_preferences(prefs_with_apps(vec!["VS Code"], 4), t0);

        let vscode = app_target(1, "VS Code");
        let slack = app_target(2, "Slack");
        tick(&mut engine, t0, &vscode, true);
        let t1 = advance_steady(&mut engine, t0, 14 * 60_000, 2_000, &vscode);

        // Switch to Slack and cross 20s dwell on first step, then reach 3m total drift.
        let t2 = t1 + 20_000;
        let first_drift = tick(&mut engine, t2, &slack, true);
        assert!(first_drift.trigger.is_none());
        let mut whisper = None;
        let mut t = t2;
        while t < t1 + 180_000 {
            t += 2_000;
            let out = tick(&mut engine, t, &slack, true);
            if out.trigger.is_some() {
                whisper = out.trigger;
            }
        }

        assert_eq!(
            whisper,
            Some(DriftWhisperTrigger {
                target_label: "VS Code".to_owned(),
                minutes_left: 6,
            })
        );
        let drift_summary = engine.summary(t);
        assert_eq!(drift_summary.focus_state, FocusLiveState::Drifting);
        assert_eq!(drift_summary.drift_apps, vec!["Slack".to_owned()]);
        assert_eq!(drift_summary.in_progress_seconds, 14 * 60);

        // Cooldown blocks a second trigger within 20m.
        let mut t_cool = t;
        for _ in 0..90 {
            t_cool += 2_000;
            let out = tick(&mut engine, t_cool, &slack, true);
            assert!(out.trigger.is_none());
        }

        // Return to VS Code for 6m banks 1 block and resets in_progress_seconds.
        let t_done = advance_steady(&mut engine, t_cool, 6 * 60_000, 2_000, &vscode);
        let done_summary = engine.summary(t_done);
        assert_eq!(done_summary.today_blocks, 1);
        assert_eq!(done_summary.in_progress_seconds, 0);
    }

    #[test]
    fn clock_reversal_and_suspend_jump_hold_block_without_false_whisper() {
        let mut engine = FocusEngine::default();
        let t0 = 10 * DAY_MS;
        engine.save_preferences(prefs_with_apps(vec!["VS Code"], 4), t0);

        let vscode = app_target(1, "VS Code");
        let slack = app_target(2, "Slack");
        tick(&mut engine, t0, &vscode, true);
        let t1 = advance_steady(&mut engine, t0, 10 * 60_000, 2_000, &vscode);
        assert_eq!(engine.in_progress_block_ms, 10 * 60_000);

        // Enter drift for 2m58s (just short of 3m whisper).
        let t2 = t1 + 20_000;
        tick(&mut engine, t2, &slack, true);
        let mut t = t2;
        while t < t1 + 178_000 {
            t += 2_000;
            assert!(tick(&mut engine, t, &slack, true).trigger.is_none());
        }
        let drift_before = engine.continuous_drift_ms;
        assert_eq!(drift_before, 178_000);

        // Backward wall-clock step (-30s) resets drift counters, adds 0 to block progress, and emits no whisper.
        let out_back = tick(&mut engine, t - 30_000, &slack, true);
        assert!(out_back.trigger.is_none());
        assert_eq!(engine.in_progress_block_ms, 10 * 60_000);
        assert_eq!(engine.continuous_drift_ms, 0);
        assert_eq!(engine.off_anchor_dwell_ms, 0);

        // Rebuild drift up to 178s (just short of 3m whisper), then suspend for +10m.
        let mut t_pre_sleep = t - 30_000 + 20_000;
        tick(&mut engine, t_pre_sleep, &slack, true);
        let target_pre_sleep = t_pre_sleep + 158_000;
        while t_pre_sleep < target_pre_sleep {
            t_pre_sleep += 2_000;
            assert!(tick(&mut engine, t_pre_sleep, &slack, true)
                .trigger
                .is_none());
        }
        assert_eq!(engine.continuous_drift_ms, 178_000);

        // Forward +10m suspend jump clears drift counters, preserves block progress, and emits no whisper.
        let t_wake = t_pre_sleep + 10 * 60_000;
        let out_jump = tick(&mut engine, t_wake, &slack, true);
        assert!(out_jump.trigger.is_none());
        assert_eq!(engine.in_progress_block_ms, 10 * 60_000);
        assert_eq!(engine.continuous_drift_ms, 0);
        assert_eq!(engine.off_anchor_dwell_ms, 0);

        // Second post-wake tick (2s later on Slack) must not trigger an immediate Drift Whisper.
        let out_post_wake = tick(&mut engine, t_wake + 2_000, &slack, true);
        assert!(out_post_wake.trigger.is_none());
        assert_eq!(engine.continuous_drift_ms, 0);

        // Waking onto anchor app resumes Steady and advances from the preserved baseline.
        let out_anchor = tick(&mut engine, t_wake + 4_000, &vscode, true);
        assert!(out_anchor.trigger.is_none());
        assert_eq!(
            engine.summary(t_wake + 4_000).focus_state,
            FocusLiveState::Steady
        );
        assert_eq!(engine.in_progress_block_ms, 10 * 60_000 + 4_000);

        // A second +10m jump directly onto anchor app adds 0 to in_progress_block_ms.
        let t_jump2 = t_wake + 4_000 + 10 * 60_000;
        assert!(tick(&mut engine, t_jump2, &vscode, true).trigger.is_none());
        assert_eq!(engine.in_progress_block_ms, 10 * 60_000 + 4_000);
    }

    #[test]
    fn rest_crescents_protect_streak_across_missed_days_and_handle_day_start_shift() {
        let mut engine = FocusEngine::default();
        let day10 = 10 * DAY_MS;
        engine.save_preferences(prefs_with_apps(vec!["VS Code"], 1), day10);
        assert_eq!(engine.summary(day10).rest_crescents, 1);

        let vscode = app_target(1, "VS Code");
        tick(&mut engine, day10, &vscode, true);
        let day10_end = advance_steady(&mut engine, day10, 20 * 60_000, 30_000, &vscode);
        let s10 = engine.summary(day10_end);
        assert_eq!(s10.today_blocks, 1);
        assert_eq!(s10.streak_days, 1);
        assert_eq!(s10.rest_crescents, 2);

        // Skip days 11 and 12; on day 13 before earning blocks, streak stays protected at 1.
        let day13 = 13 * DAY_MS + 3_600_000;
        assert_eq!(engine.summary(day13).streak_days, 1);

        // Meeting goal on day 13 consumes 2 crescents, advances streak to 2, and banks +1 crescent.
        tick(&mut engine, day13, &vscode, true);
        let day13_end = advance_steady(&mut engine, day13, 20 * 60_000, 30_000, &vscode);
        let s13 = engine.summary(day13_end);
        assert_eq!(s13.today_blocks, 1);
        assert_eq!(s13.streak_days, 2);
        assert_eq!(s13.rest_crescents, 1);

        // Shift day_start_hour from 0 to 6 at 01:20 on day 13 -> today_index drops to 12 <= 13.
        let mut shifted = prefs_with_apps(vec!["VS Code"], 1);
        shifted.day_start_hour = 6;
        engine.save_preferences(shifted, day13_end);
        let s_shifted = engine.summary(day13_end);
        assert_eq!(s_shifted.streak_days, 2);
        assert_eq!(s_shifted.rest_crescents, 1);

        // Earning another block while today_index <= last_goal_met_day does not double-award or panic.
        let after_extra = advance_steady(&mut engine, day13_end, 20 * 60_000, 30_000, &vscode);
        let s_extra = engine.summary(after_extra);
        assert_eq!(s_extra.streak_days, 2);
        assert_eq!(s_extra.rest_crescents, 1);
    }

    #[test]
    fn startup_and_same_window_do_not_record_switches() {
        let mut engine = FocusEngine::default();
        let t0 = 1_700_000_000_000;
        let target = ext(10);

        engine.observe(FocusObserveInput {
            now_ms: t0,
            focus: target.as_ref().map(|o| o.as_ref()),
            idle_seconds: Some(0),
            work_minutes: 20,
            overlay_active: false,
            whisper_allowed: false,
        });
        engine.observe(FocusObserveInput {
            now_ms: t0 + 2_000,
            focus: target.as_ref().map(|o| o.as_ref()),
            idle_seconds: Some(1),
            work_minutes: 20,
            overlay_active: false,
            whisper_allowed: false,
        });
        assert_eq!(engine.summary(t0 + 2_000).last_day_switches, 0);
        assert!(engine.summary(t0 + 2_000).probe_available);
    }

    #[test]
    fn switching_between_external_windows_counts_transitions_and_ignores_unfocus() {
        let mut engine = FocusEngine::default();
        let t0 = 1_700_000_000_000;
        let run = |engine: &mut FocusEngine, ts: u64, f: Option<Option<FocusTarget>>| {
            engine.observe(FocusObserveInput {
                now_ms: ts,
                focus: f.as_ref().map(|o| o.as_ref()),
                idle_seconds: Some(0),
                work_minutes: 20,
                overlay_active: false,
                whisper_allowed: false,
            });
        };

        run(&mut engine, t0, ext(1));
        run(&mut engine, t0 + 2_000, ext(2));
        run(&mut engine, t0 + 4_000, unfocus(99));
        run(&mut engine, t0 + 6_000, ext(2));
        run(&mut engine, t0 + 8_000, unfocus(99));
        run(&mut engine, t0 + 10_000, ext(3));

        let summary = engine.summary(t0 + 10_000);
        assert_eq!(summary.last_day_switches, 2);
        assert_eq!(summary.last_week_switches, 2);
    }

    #[test]
    fn probe_failures_afk_and_suspend_gaps_reset_baseline_without_fabricating_switches() {
        let mut engine = FocusEngine::default();
        let t0 = 1_700_000_000_000;
        let run = |engine: &mut FocusEngine, ts: u64, f: Option<Option<FocusTarget>>, idle: u64| {
            engine.observe(FocusObserveInput {
                now_ms: ts,
                focus: f.as_ref().map(|o| o.as_ref()),
                idle_seconds: Some(idle),
                work_minutes: 20,
                overlay_active: false,
                whisper_allowed: false,
            });
        };

        run(&mut engine, t0, ext(1), 0);
        run(&mut engine, t0 + 2_000, None, 0);
        assert!(!engine.summary(t0 + 2_000).probe_available);
        assert_eq!(engine.summary(t0 + 2_000).focus_state, FocusLiveState::Held);

        run(&mut engine, t0 + 4_000, ext(2), 0);
        assert!(engine.summary(t0 + 4_000).probe_available);

        run(&mut engine, t0 + 6_000, ext(2), AFK_THRESHOLD_SECONDS);
        run(&mut engine, t0 + 8_000, ext(3), 0);
        run(
            &mut engine,
            t0 + 8_000 + MAX_CONTINUITY_GAP_MS + 1_000,
            ext(4),
            0,
        );

        assert_eq!(engine.summary(t0 + 100_000).last_day_switches, 0);
    }

    #[test]
    fn unanchored_switch_rate_triggers_drift_and_snooze_or_whisper_gate_suppresses_trigger() {
        let mut engine = FocusEngine::default();
        let t0 = 10 * DAY_MS;

        // 8 switches inside 3 minutes without anchor apps triggers Drifting.
        for i in 0..9_u64 {
            let target = app_target(i + 1, if i % 2 == 0 { "Safari" } else { "Slack" });
            tick(&mut engine, t0 + i * 2_000, &target, true);
        }
        assert_eq!(
            engine.summary(t0 + 16_000).focus_state,
            FocusLiveState::Drifting
        );

        // Snooze suppresses whisper while rapid switching keeps drift active for >3m.
        engine.snooze_whisper(Some(30), t0 + 16_000);
        let mut t = t0 + 16_000;
        for step in 1..=100_u64 {
            t += 2_000;
            let id = if step % 5 == 0 { step + 100 } else { 2 };
            let target = app_target(id, if id == 2 { "Slack" } else { "Safari" });
            assert!(tick(&mut engine, t, &target, true).trigger.is_none());
        }
        let safari = app_target(500, "Safari");
        assert!(tick(&mut engine, t + 2_000, &safari, false)
            .trigger
            .is_none());

        // Clearing snooze allows whisper on next active drift tick.
        engine.snooze_whisper(None, t + 2_000);
        let slack = app_target(501, "Slack");
        let out = tick(&mut engine, t + 4_000, &slack, true);
        assert_eq!(
            out.trigger,
            Some(DriftWhisperTrigger {
                target_label: "Focus".to_owned(),
                minutes_left: 20,
            })
        );
    }

    #[test]
    fn range_counts_and_block_range_counts_align_with_boundaries() {
        let mut engine = FocusEngine::default();
        let day0 = 10 * DAY_MS;
        let day1 = day0 + DAY_MS;
        let day2 = day1 + DAY_MS;

        let t_a = app_target(1, "VS Code");
        let t_b = app_target(2, "Terminal");
        tick(&mut engine, day0, &t_a, false);
        tick(&mut engine, day0 + 2_000, &t_b, false);
        tick(&mut engine, day0 + 4_000, &t_a, false);
        let day0_done = advance_steady(&mut engine, day0 + 4_000, 20 * 60_000, 30_000, &t_a);

        tick(&mut engine, day1, &t_a, false);
        tick(&mut engine, day1 + 2_000, &t_b, false);

        let switches = engine
            .range_counts(&[day0, day1, day2], day2)
            .expect("valid switch boundaries");
        assert_eq!(switches, vec![2, 1]);

        let blocks = engine
            .block_range_counts(&[day0, day1, day2], day2)
            .expect("valid block boundaries");
        assert_eq!(blocks, vec![1, 0]);
        assert!(day0_done < day1);
    }

    #[test]
    fn return_anchor_payload_combines_task_apps_and_parked_count() {
        let mut engine = FocusEngine::default();
        let t0 = 10 * DAY_MS;
        assert_eq!(engine.return_anchor_payload(), None);

        engine.save_preferences(
            FocusPreferencesInput {
                daily_goal_blocks: 4,
                drift_whisper_enabled: true,
                anchor_task: "  Ship\nauth\x07 ".to_owned(),
                anchor_apps: vec!["VS Code".to_owned(), "vs code".to_owned()],
                tz_offset_minutes: 0,
                day_start_hour: 0,
            },
            t0,
        );
        engine
            .add_parked_impulse("Check flight".to_owned(), t0 + 1_000)
            .expect("park impulse");

        assert_eq!(
            engine.return_anchor_payload(),
            Some(BreakReturnAnchor {
                label: Some("Ship auth · VS Code".to_owned()),
                parked_count: 1,
            })
        );
    }

    #[test]
    fn anchored_switch_rate_and_none_app_name_fallback_detect_drift() {
        let mut engine = FocusEngine::default();
        let t0 = 10 * DAY_MS;
        engine.save_preferences(prefs_with_apps(vec!["VS Code"], 4), t0);

        // 6 switches within 3m triggers Drifting even when each off-anchor stay is <20s.
        for i in 0..7_u64 {
            let name = if i % 2 == 0 { "VS Code" } else { "Arc" };
            tick(&mut engine, t0 + i * 2_000, &app_target(i + 1, name), false);
        }
        assert_eq!(
            engine.summary(t0 + 12_000).focus_state,
            FocusLiveState::Drifting
        );

        // When app_name is None (Sway/Windows), even with anchor_apps set, uses >=8 switch threshold.
        let mut no_name_engine = FocusEngine::default();
        no_name_engine.save_preferences(prefs_with_apps(vec!["VS Code"], 4), t0);
        for i in 0..7_u64 {
            let target = FocusTarget {
                id: i + 1,
                is_unfocus: false,
                app_name: None,
            };
            tick(&mut no_name_engine, t0 + i * 2_000, &target, false);
        }
        assert_eq!(
            no_name_engine.summary(t0 + 12_000).focus_state,
            FocusLiveState::Steady
        );
        for i in 7..9_u64 {
            let target = FocusTarget {
                id: i + 1,
                is_unfocus: false,
                app_name: None,
            };
            tick(&mut no_name_engine, t0 + i * 2_000, &target, false);
        }
        assert_eq!(
            no_name_engine.summary(t0 + 16_000).focus_state,
            FocusLiveState::Drifting
        );
    }

    #[test]
    fn overlay_afk_and_unfocus_hold_progress_and_sanitize_strips_unicode_separators() {
        let mut engine = FocusEngine::default();
        let t0 = 10 * DAY_MS;
        let vscode = app_target(1, "VS Code");
        tick(&mut engine, t0, &vscode, false);
        let t1 = advance_steady(&mut engine, t0, 5 * 60_000, 2_000, &vscode);
        assert_eq!(engine.summary(t1).in_progress_seconds, 5 * 60);

        engine.observe(FocusObserveInput {
            now_ms: t1 + 2_000,
            focus: Some(Some(&vscode)),
            idle_seconds: Some(0),
            work_minutes: 20,
            overlay_active: true,
            whisper_allowed: false,
        });
        assert_eq!(engine.summary(t1 + 2_000).focus_state, FocusLiveState::Held);
        assert_eq!(engine.summary(t1 + 2_000).in_progress_seconds, 5 * 60);

        assert_eq!(
            sanitize_single_line_text("  A\u{2028}B\u{2029}C\x00\x1b ", 20).as_deref(),
            Some("A B C")
        );
        assert!(engine
            .add_parked_impulse("  \n\t\x07\0 ".into(), t1)
            .is_err());
    }

    #[test]
    fn recent_apps_cap_6_drift_apps_cap_2_and_missed_days_beyond_crescents_reset_streak() {
        let mut engine = FocusEngine::default();
        let day10 = 10 * DAY_MS;
        engine.save_preferences(prefs_with_apps(vec!["VS Code"], 1), day10);

        let names = ["App1", "App2", "App3", "App4", "App5", "App6", "App7"];
        for (idx, name) in names.iter().enumerate() {
            tick(
                &mut engine,
                day10 + idx as u64 * 25_000,
                &app_target(idx as u64 + 1, name),
                false,
            );
        }
        let s = engine.summary(day10 + 150_000);
        assert_eq!(
            s.recent_apps,
            vec!["App7", "App6", "App5", "App4", "App3", "App2"]
        );
        assert_eq!(s.drift_apps, vec!["App6", "App7"]);

        // Meet goal on day 10 (after 3m switch window clears) -> streak 1, crescents 2.
        let vscode = app_target(99, "VS Code");
        let t_work = day10 + 400_000;
        tick(&mut engine, t_work, &vscode, false);
        let t_done = advance_steady(&mut engine, t_work, 20 * 60_000, 30_000, &vscode);
        assert_eq!(engine.summary(t_done).streak_days, 1);
        assert_eq!(engine.summary(t_done).rest_crescents, 2);

        // Skip 3 days (days 11, 12, 13 -> missed = 3 > 2 crescents) -> on day 14 streak breaks to 0.
        let day14 = 14 * DAY_MS + 60_000;
        assert_eq!(engine.summary(day14).streak_days, 0);
        assert_eq!(engine.summary(day14).rest_crescents, 2);

        // Meeting goal on day 14 restarts streak at 1 without burning the un-bridged crescents.
        tick(&mut engine, day14, &vscode, false);
        let day14_done = advance_steady(&mut engine, day14, 20 * 60_000, 30_000, &vscode);
        assert_eq!(engine.summary(day14_done).streak_days, 1);
        assert_eq!(engine.summary(day14_done).rest_crescents, 2);
    }

    #[test]
    fn anchor_task_caps_at_80_scalar_chars_and_anchor_apps_caps_at_4_unique() {
        let mut engine = FocusEngine::default();
        let t0 = 10 * DAY_MS;

        let long_task = format!("  {}  ", "é".repeat(120));
        engine.save_preferences(
            FocusPreferencesInput {
                daily_goal_blocks: 4,
                drift_whisper_enabled: true,
                anchor_task: long_task,
                anchor_apps: vec![
                    "VS Code".into(),
                    "vs code".into(),
                    "Terminal".into(),
                    "Arc".into(),
                    "Figma".into(),
                    "Notes".into(),
                    "Slack".into(),
                ],
                tz_offset_minutes: 0,
                day_start_hour: 0,
            },
            t0,
        );

        let summary = engine.summary(t0);
        assert_eq!(summary.anchor_task.chars().count(), 80);
        assert_eq!(summary.anchor_task, "é".repeat(80));
        assert_eq!(
            summary.anchor_apps,
            vec!["VS Code", "Terminal", "Arc", "Figma"]
        );
    }

    #[test]
    fn save_preferences_on_next_day_before_observe_rolls_over_in_progress_block() {
        let mut engine = FocusEngine::default();
        let day10 = 10 * DAY_MS;
        let vscode = app_target(1, "VS Code");
        tick(&mut engine, day10, &vscode, false);
        let day10_after = advance_steady(&mut engine, day10, 10 * 60_000, 30_000, &vscode);
        assert_eq!(engine.summary(day10_after).in_progress_seconds, 10 * 60);

        // Simulate restart on day 11 where save_preferences runs before the first observe() tick.
        let day11 = 11 * DAY_MS + 60_000;
        engine.save_preferences(prefs_with_apps(vec!["VS Code"], 4), day11);
        assert_eq!(engine.in_progress_block_ms, 0);
        assert_eq!(engine.summary(day11).in_progress_seconds, 0);

        // Subsequent first tick on day 11 starts from 0s, not yesterday's 10m.
        tick(&mut engine, day11 + 1_000, &vscode, false);
        tick(&mut engine, day11 + 3_000, &vscode, false);
        assert_eq!(engine.summary(day11 + 3_000).in_progress_seconds, 2);
    }
}
