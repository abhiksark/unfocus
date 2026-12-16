/**
 * Local-first focus state, horizon formatting, draft protection, and window payload helpers.
 */

import type { RefreshState } from "./refresh-state";
import { formatActivityDuration } from "./today-activity";

export type FocusLiveState = "steady" | "drifting" | "held" | "idle";

export type ParkedImpulse = {
  id: number;
  text: string;
  createdAtMs: number;
};

export type FocusPreferencesInput = {
  dailyGoalBlocks: number;
  driftWhisperEnabled: boolean;
  anchorTask: string;
  anchorApps: string[];
  tzOffsetMinutes: number;
  dayStartHour: number;
};

export type FocusSwitchSummary = {
  windowLabel: string;
  windowSeconds: number;
  lastDaySwitches: number;
  lastWeekSwitches: number;
  probeAvailable: boolean;
  focusState: FocusLiveState;
  currentApp: string | null;
  recentApps: string[];
  driftApps: string[];
  inProgressSeconds: number;
  blockTargetSeconds: number;
  todayBlocks: number;
  dailyGoalBlocks: number;
  streakDays: number;
  restCrescents: number;
  driftWhisperEnabled: boolean;
  whisperSnoozedUntilMs: number | null;
  anchorTask: string;
  anchorApps: string[];
  parkedImpulses: ParkedImpulse[];
};

export type BreakReturnAnchor = {
  label: string | null;
  parkedCount: number;
};

export type DriftWhisperPayload = {
  targetLabel: string;
  minutesLeft: number;
};

export type FocusBlockSegment = "done" | "steady" | "holding" | "empty";

declare global {
  interface Window {
    readonly __UNFOCUS_RETURN_ANCHOR__?: BreakReturnAnchor;
    readonly __UNFOCUS_DRIFT_WHISPER__?: DriftWhisperPayload;
  }
}

const MIN_GOAL_BLOCKS = 1;
const MAX_GOAL_BLOCKS = 8;
const DEFAULT_BLOCK_TARGET_SECONDS = 1_200;

function sanitizePositiveInt(value: number): number {
  return Number.isFinite(value) && value > 0 ? Math.floor(value) : 0;
}

function minuteUnit(minutes: number): string {
  return minutes === 1 ? "minute" : "minutes";
}

function nonEmptyStrings(values: readonly string[]): string[] {
  return values.map((value) => value.trim()).filter((value) => value.length > 0);
}

function driftAccentCopy(driftApps: readonly string[]): string {
  const clean = nonEmptyStrings(driftApps);
  if (clean.length === 1) return `wandered to ${clean[0]}`;
  if (clean.length >= 2) return `wandered to ${clean[0]} & ${clean[1]}`;
  return "rapid window switching";
}

/** Calm, emoji-free Newsreader-ready copy for the Focus Horizon header. */
export function focusEditorialCopy(summary: FocusSwitchSummary): {
  headline: string;
  accentPart: string | null;
  subtitle: string;
} {
  const inProgress = sanitizePositiveInt(summary.inProgressSeconds);
  const elapsedMinutes = Math.floor(inProgress / 60);
  const targetSeconds =
    Number.isFinite(summary.blockTargetSeconds) && summary.blockTargetSeconds > 0
      ? summary.blockTargetSeconds
      : DEFAULT_BLOCK_TARGET_SECONDS;
  const remainingMinutes = Math.max(1, Math.ceil(Math.max(0, targetSeconds - inProgress) / 60));
  const todayBlocks = sanitizePositiveInt(summary.todayBlocks);
  const goalBlocks = sanitizePositiveInt(summary.dailyGoalBlocks);
  const nextBlock = todayBlocks + 1;
  const anchorApps = nonEmptyStrings(summary.anchorApps);
  const anchorTask = summary.anchorTask.trim();
  const currentApp = summary.currentApp?.trim() || null;

  if (goalBlocks > 0 && todayBlocks >= goalBlocks) {
    const subtitle =
      summary.focusState === "steady" && inProgress > 0
        ? `${todayBlocks} of ${goalBlocks} blocks banked · ${remainingMinutes} steady ${minuteUnit(remainingMinutes)} toward an extra block.`
        : todayBlocks > goalBlocks
          ? `${todayBlocks} blocks banked today — past your ${goalBlocks}-block goal.`
          : `${todayBlocks} of ${goalBlocks} blocks banked today. Keep flowing or rest whenever you are ready.`;
    return { headline: "Daily focus goal complete", accentPart: null, subtitle };
  }

  if (summary.focusState === "drifting") {
    const targetPhrase =
      anchorApps.length > 0
        ? ` in ${anchorApps[0]}`
        : anchorTask.length > 0
          ? ` on ${anchorTask}`
          : "";
    return {
      headline: elapsedMinutes > 0 ? `Holding at ${elapsedMinutes}m —` : "Holding here —",
      accentPart: driftAccentCopy(summary.driftApps),
      subtitle: `Your progress is safe. ${remainingMinutes} steady ${minuteUnit(remainingMinutes)}${targetPhrase} banks block ${nextBlock}.`
    };
  }

  if (summary.focusState === "steady") {
    const activeApp = currentApp ?? anchorApps[0] ?? null;
    const pinnedTarget =
      anchorApps.length === 1
        ? anchorApps[0]
        : anchorApps.length > 1
          ? "your pinned apps"
          : null;
    const subtitle = pinnedTarget
      ? `${remainingMinutes} steady ${minuteUnit(remainingMinutes)} in ${pinnedTarget} banks block ${nextBlock}.`
      : anchorTask.length > 0
        ? `${remainingMinutes} steady ${minuteUnit(remainingMinutes)} on ${anchorTask} banks block ${nextBlock}.`
        : `${remainingMinutes} steady ${minuteUnit(remainingMinutes)} banks block ${nextBlock}. Pin an app below to catch drift sooner.`;
    return {
      headline: activeApp ? `Steady in ${activeApp}` : "Steady focus",
      accentPart: null,
      subtitle
    };
  }

  if (summary.focusState === "held") {
    if (!summary.probeAvailable && inProgress <= 0) {
      return {
        headline: "Focus tracking unavailable",
        accentPart: null,
        subtitle:
          "Window probe is unavailable right now. You can still park impulses and track breaks."
      };
    }
    if (elapsedMinutes > 0) {
      return {
        headline: `Holding at ${elapsedMinutes}m`,
        accentPart: null,
        subtitle: summary.probeAvailable
          ? `Your progress is safe. ${remainingMinutes} ${minuteUnit(remainingMinutes)} left for block ${nextBlock}.`
          : "Probe is unavailable right now; your progress is safe."
      };
    }
    return {
      headline: "Holding steady",
      accentPart: null,
      subtitle: "Your progress pauses cleanly while you rest or check Unfocus."
    };
  }

  const idleSubtitle = !summary.probeAvailable
    ? "Focus probe is unavailable right now. The break timer is unaffected."
    : anchorApps.length > 0
      ? `Switch to ${anchorApps[0]} to begin block ${nextBlock}.`
      : anchorTask.length > 0
        ? `Start ${anchorTask} to begin block ${nextBlock}.`
        : `Switch to any workspace to begin block ${nextBlock}.`;

  return { headline: "Ready when you start", accentPart: null, subtitle: idleSubtitle };
}

/** Build the 1..=8 Focus Horizon block segments and clamped fill percentages. */
export function focusBlockSegments(
  summary: Pick<
    FocusSwitchSummary,
    "todayBlocks" | "dailyGoalBlocks" | "inProgressSeconds" | "blockTargetSeconds" | "focusState"
  >
): Array<{ state: FocusBlockSegment; fillPercent: number }> {
  const goal = Math.max(
    MIN_GOAL_BLOCKS,
    Math.min(
      MAX_GOAL_BLOCKS,
      Number.isFinite(summary.dailyGoalBlocks) ? Math.floor(summary.dailyGoalBlocks) : 4
    )
  );
  const doneCount = Math.min(goal, sanitizePositiveInt(summary.todayBlocks));
  const targetSeconds =
    Number.isFinite(summary.blockTargetSeconds) && summary.blockTargetSeconds > 0
      ? summary.blockTargetSeconds
      : DEFAULT_BLOCK_TARGET_SECONDS;
  const inProgress =
    Number.isFinite(summary.inProgressSeconds) && summary.inProgressSeconds > 0
      ? summary.inProgressSeconds
      : 0;
  const fillPercent = Math.round(Math.max(0, Math.min(100, (inProgress / targetSeconds) * 100)));

  return Array.from({ length: goal }, (_, index) => {
    if (index < doneCount) return { state: "done", fillPercent: 100 };
    if (index > doneCount) return { state: "empty", fillPercent: 0 };
    if (summary.focusState === "steady") return { state: "steady", fillPercent };
    if (summary.focusState === "drifting" || summary.focusState === "held" || inProgress > 0) {
      return { state: "holding", fillPercent };
    }
    return { state: "empty", fillPercent: 0 };
  });
}

/** Preserve unsaved typing when a background poll updates committed server values. */
export function syncInputDraft(
  currentDraft: string,
  incomingCommitted: string,
  isFocused: boolean
): string {
  return isFocused ? currentDraft : incomingCommitted;
}

export type FocusPreferencePatch = Partial<
  Pick<
    FocusPreferencesInput,
    "dailyGoalBlocks" | "driftWhisperEnabled" | "anchorTask" | "anchorApps"
  >
>;

export type OptimisticFocusPreferencesState = {
  pendingPatch: FocusPreferencePatch;
  inFlightCount: number;
};

/** Create an empty optimistic preference overlay with no in-flight saves. */
export function createOptimisticFocusPreferencesState(): OptimisticFocusPreferencesState {
  return { pendingPatch: {}, inFlightCount: 0 };
}

/** Merge committed summary preferences with any in-flight optimistic overrides. */
export function resolveEffectiveFocusSummary(
  summary: FocusSwitchSummary,
  optimistic: OptimisticFocusPreferencesState
): FocusSwitchSummary {
  const { pendingPatch } = optimistic;
  if (
    pendingPatch.dailyGoalBlocks === undefined &&
    pendingPatch.driftWhisperEnabled === undefined &&
    pendingPatch.anchorTask === undefined &&
    pendingPatch.anchorApps === undefined
  ) {
    return summary;
  }
  return {
    ...summary,
    dailyGoalBlocks: pendingPatch.dailyGoalBlocks ?? summary.dailyGoalBlocks,
    driftWhisperEnabled: pendingPatch.driftWhisperEnabled ?? summary.driftWhisperEnabled,
    anchorTask: pendingPatch.anchorTask ?? summary.anchorTask,
    anchorApps: pendingPatch.anchorApps ?? summary.anchorApps
  };
}

/** Layer a new preference patch onto in-flight edits and produce the full IPC payload. */
export function applyOptimisticFocusPreferencePatch(
  state: OptimisticFocusPreferencesState,
  summary: Pick<
    FocusSwitchSummary,
    "dailyGoalBlocks" | "driftWhisperEnabled" | "anchorTask" | "anchorApps"
  >,
  patch: FocusPreferencePatch,
  context: Pick<FocusPreferencesInput, "tzOffsetMinutes" | "dayStartHour">
): {
  nextState: OptimisticFocusPreferencesState;
  preferences: FocusPreferencesInput;
} {
  const nextPatch: FocusPreferencePatch = {
    ...state.pendingPatch,
    ...patch
  };
  const rawGoal = nextPatch.dailyGoalBlocks ?? summary.dailyGoalBlocks;
  const clampedGoal = Math.max(
    MIN_GOAL_BLOCKS,
    Math.min(MAX_GOAL_BLOCKS, Number.isFinite(rawGoal) ? Math.floor(rawGoal) : 4)
  );
  if (nextPatch.dailyGoalBlocks !== undefined) {
    nextPatch.dailyGoalBlocks = clampedGoal;
  }
  const anchorApps = [...(nextPatch.anchorApps ?? summary.anchorApps)];
  if (nextPatch.anchorApps !== undefined) {
    nextPatch.anchorApps = anchorApps;
  }

  return {
    nextState: {
      pendingPatch: nextPatch,
      inFlightCount: state.inFlightCount + 1
    },
    preferences: {
      dailyGoalBlocks: clampedGoal,
      driftWhisperEnabled: nextPatch.driftWhisperEnabled ?? summary.driftWhisperEnabled,
      anchorTask: nextPatch.anchorTask ?? summary.anchorTask,
      anchorApps,
      tzOffsetMinutes: context.tzOffsetMinutes,
      dayStartHour: context.dayStartHour
    }
  };
}

/** Clear optimistic overrides only once the last in-flight preference save settles. */
export function settleOptimisticFocusPreferenceSave(
  state: OptimisticFocusPreferencesState
): OptimisticFocusPreferencesState {
  const remaining = Math.max(0, state.inFlightCount - 1);
  return remaining === 0
    ? { pendingPatch: {}, inFlightCount: 0 }
    : { pendingPatch: state.pendingPatch, inFlightCount: remaining };
}

/** Restore a failed impulse draft only when the user has not typed a replacement. */
export function resolveImpulseDraftAfterSubmit(
  currentDraft: string,
  submittedText: string,
  ok: boolean | void
): string {
  if (ok === false && currentDraft === "") {
    return submittedText;
  }
  return currentDraft;
}

/** Calm break-return reminder line for the final seconds of a break overlay. */
export function formatBreakReturnLine(anchor: BreakReturnAnchor | null): string | null {
  if (!anchor) return null;
  const cleanLabel = typeof anchor.label === "string" ? anchor.label.trim() : "";
  const parkedCount = sanitizePositiveInt(anchor.parkedCount);
  if (!cleanLabel && parkedCount === 0) return null;

  const parts: string[] = [];
  if (cleanLabel) parts.push(`Returning to · ${cleanLabel}`);
  if (parkedCount > 0) {
    parts.push(`${parkedCount} parked ${parkedCount === 1 ? "thought" : "thoughts"} waiting in Unfocus`);
  }
  return parts.join(" · ");
}

function resolveWindowObject(win?: unknown): Record<string, unknown> | null {
  const candidate = win !== undefined ? win : typeof window !== "undefined" ? window : undefined;
  return candidate !== null && typeof candidate === "object"
    ? (candidate as Record<string, unknown>)
    : null;
}

/** Read and validate the native break-return anchor injected into overlay windows. */
export function readWindowBreakReturnAnchor(win?: unknown): BreakReturnAnchor | null {
  const target = resolveWindowObject(win);
  const raw = target?.__UNFOCUS_RETURN_ANCHOR__;
  if (!raw || typeof raw !== "object") return null;

  const payload = raw as Record<string, unknown>;
  if (payload.label !== null && payload.label !== undefined && typeof payload.label !== "string") {
    return null;
  }
  const cleanLabel = typeof payload.label === "string" ? payload.label.trim() || null : null;
  const parkedCount =
    typeof payload.parkedCount === "number" ? sanitizePositiveInt(payload.parkedCount) : 0;

  if (cleanLabel === null && parkedCount === 0) return null;
  return { label: cleanLabel, parkedCount };
}

/** Read and validate the native drift-whisper payload injected into cue-drift windows. */
export function readWindowDriftWhisper(win?: unknown): DriftWhisperPayload | null {
  const target = resolveWindowObject(win);
  const raw = target?.__UNFOCUS_DRIFT_WHISPER__;
  if (!raw || typeof raw !== "object") return null;

  const payload = raw as Record<string, unknown>;
  if (typeof payload.targetLabel !== "string") return null;
  const targetLabel = payload.targetLabel.trim();
  if (!targetLabel) return null;
  if (
    typeof payload.minutesLeft !== "number" ||
    !Number.isFinite(payload.minutesLeft) ||
    payload.minutesLeft < 0
  ) {
    return null;
  }

  return { targetLabel, minutesLeft: Math.floor(payload.minutesLeft) };
}

/** Format a calm count string for focus switches. */
export function formatFocusSwitchCount(count: number): string {
  const safe = sanitizePositiveInt(count);
  return safe === 1 ? "1 switch" : `${safe} switches`;
}

/**
 * Observational hourly rate when at least 15 active minutes exist.
 * Returns null when active time is too short to make a rate meaningful.
 */
export function formatFocusSwitchRate(switches: number, activeSeconds: number): string | null {
  if (!Number.isFinite(switches) || !Number.isFinite(activeSeconds)) return null;
  if (switches <= 0 || activeSeconds < 15 * 60) return null;
  const perHour = Math.round(switches / (activeSeconds / 3_600));
  if (perHour <= 0) return null;
  return `~${perHour}/active hr`;
}

/**
 * Human-readable average active time between switches (e.g. "~4m avg").
 * Pairs naturally with Active / Longest stretch durations; returns null when
 * there isn't enough active time or switches for a meaningful cadence.
 */
export function formatAverageSwitchCadence(
  switches: number,
  activeSeconds: number
): string | null {
  if (!Number.isFinite(switches) || !Number.isFinite(activeSeconds)) return null;
  if (switches < 2 || activeSeconds < 15 * 60) return null;
  const avgSeconds = Math.round(activeSeconds / switches);
  if (avgSeconds < 60) return "<1m avg";
  return `~${formatActivityDuration(avgSeconds)} avg`;
}

/**
 * Proportional height percentage (0–100) for a switching-rhythm stem.
 * Uses a calm floor so quiet days with 1–3 switches stay visually low
 * instead of stretching to 100%.
 */
export function focusSwitchStemHeight(
  count: number,
  maxCount: number,
  windowMinutes = 30
): number {
  if (!Number.isFinite(count) || count <= 0) return 0;
  const floor = windowMinutes >= 60 ? 24 : 12;
  const ceiling = Math.max(floor, Number.isFinite(maxCount) ? maxCount : 0);
  const ratio = Math.min(1, count / ceiling);
  return Math.max(14, Math.round(ratio * 100));
}

export type RhythmIntervalSample = {
  startMs: number;
  endMs: number;
  active: number;
  focusSwitches: number | null;
};

/**
 * Calm one-line observation highlighting the steadiest active period and
 * busiest switching period in the current window, when enough active data exists.
 */
export function describeSwitchRhythm(intervals: RhythmIntervalSample[]): string | null {
  const activeWithSwitches = intervals.filter(
    (interval) => interval.active >= 0.35 && interval.focusSwitches !== null
  );
  if (activeWithSwitches.length < 3) return null;

  let busiest = activeWithSwitches[0];
  let steadiest = activeWithSwitches[0];
  for (const interval of activeWithSwitches) {
    if ((interval.focusSwitches ?? 0) > (busiest.focusSwitches ?? 0)) {
      busiest = interval;
    }
    if ((interval.focusSwitches ?? 0) < (steadiest.focusSwitches ?? 0)) {
      steadiest = interval;
    }
  }

  const busiestCount = busiest.focusSwitches ?? 0;
  const steadiestCount = steadiest.focusSwitches ?? 0;
  if (busiestCount === 0 || busiestCount - steadiestCount < 4) return null;

  const fmt = new Intl.DateTimeFormat([], { hour: "numeric", minute: "2-digit" });
  return `Steadiest around ${fmt.format(steadiest.startMs)} (${formatFocusSwitchCount(steadiestCount)}) · Most switching around ${fmt.format(busiest.startMs)} (${formatFocusSwitchCount(busiestCount)}).`;
}

/** Primary observational caption for the rolling 24-hour focus-switch summary. */
export function focusSwitchCaption(summary: FocusSwitchSummary): string {
  if (!summary.probeAvailable && summary.lastDaySwitches === 0) {
    return "Focus-switch probe is unavailable right now. The break timer is unaffected.";
  }
  if (!summary.probeAvailable) {
    return "Focus-switch probe is unavailable; earlier switches in this window are still shown.";
  }
  if (summary.lastDaySwitches === 0) {
    return "Window and app switches only · no titles or apps are recorded.";
  }
  return "Window and app switches only · no titles or apps are recorded.";
}

/** Quiet seven-day context line. */
export function weekFocusSwitchCaption(summary: FocusSwitchSummary): string {
  const total = sanitizePositiveInt(summary.lastWeekSwitches);
  if (total === 0) return "";
  return total === 1
    ? "1 switch in the last seven days."
    : `${total} switches in the last seven days.`;
}

export function focusSwitchRefreshCaption(state: RefreshState<FocusSwitchSummary>): string {
  switch (state.status) {
    case "loading":
      return "Reading local focus-switch history…";
    case "fresh":
      return focusSwitchCaption(state.data);
    case "stale":
      return "Focus switches are unavailable; last known summary shown. The break timer is unaffected.";
    case "unavailable":
      return "Focus switches are unavailable right now. The break timer is unaffected.";
  }
}

/**
 * Calm monochrome opacity for the switching-rhythm micro-track beneath each bar.
 * Normalized to switches per 30 minutes so 30-minute and 60-minute bars share
 * one visual scale without judgmental color coding.
 */
export function focusSwitchRhythmOpacity(count: number, windowMinutes = 30): number {
  if (!Number.isFinite(count) || count <= 0 || !Number.isFinite(windowMinutes) || windowMinutes <= 0) {
    return 0;
  }
  const perHalfHour = (count * 30) / windowMinutes;
  if (perHalfHour <= 3) return 0.28;
  if (perHalfHour <= 10) return 0.5;
  if (perHalfHour <= 20) return 0.74;
  return 0.96;
}
