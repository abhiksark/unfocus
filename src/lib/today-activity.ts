/**
 * Rolling-window continuous activity and AFK summary from the native idle probe.
 * Observe-only: no keylogging and no effect on the break timer.
 */

import type { RefreshState, RefreshStatus } from "./refresh-state";

export type ActivityKind = "active" | "afk" | "unknown";
export type ActivityProbeStatus = "pending" | "available" | "failed";

export type StripBucket = {
  activeRatio: number;
  afkRatio: number;
};

export type TodayActivity = {
  windowLabel: string;
  windowSeconds: number;
  activeSeconds: number;
  afkSeconds: number;
  unknownSeconds: number;
  longestActiveSeconds: number;
  deepBlockCount: number;
  deepBlockMinSeconds: number;
  afkThresholdSeconds: number;
  currentKind: ActivityKind | null;
  probeStatus: ActivityProbeStatus;
  strip: StripBucket[];
};

const SECONDS_PER_MINUTE = 60;
const SECONDS_PER_HOUR = 60 * SECONDS_PER_MINUTE;
const INITIAL_SUMMARY_SECONDS = SECONDS_PER_MINUTE;

/** Compact duration for dashboard stats (e.g. "4h 12m", "47m", "<1m", "0m"). */
export function formatActivityDuration(totalSeconds: number): string {
  if (!Number.isFinite(totalSeconds) || totalSeconds < 0) return "—";
  if (totalSeconds === 0) return "0m";
  const seconds = Math.floor(totalSeconds);
  if (seconds < SECONDS_PER_MINUTE) return "<1m";
  const hours = Math.floor(seconds / SECONDS_PER_HOUR);
  const minutes = Math.floor((seconds % SECONDS_PER_HOUR) / SECONDS_PER_MINUTE);
  if (hours === 0) return `${minutes}m`;
  if (minutes === 0) return `${hours}h`;
  return `${hours}h ${minutes}m`;
}

/**
 * Live status under the Your day title.
 * Distinct for probe-down vs unknown classification vs active/away.
 */
export function currentKindLabel(
  kind: ActivityKind | null,
  probeStatus: ActivityProbeStatus
): string {
  if (probeStatus === "pending") return "Checking presence";
  if (probeStatus === "failed") return "Presence probe unavailable";
  if (kind === null || kind === "unknown") return "Waiting for presence samples";
  if (kind === "active") return "At the keyboard";
  return "Away from the keyboard";
}

/** The Your day context must never describe retained stale data as live. */
export function activityStatusCaption(
  activity: Pick<TodayActivity, "currentKind" | "probeStatus"> | null,
  refreshStatus: RefreshStatus
): string {
  if (refreshStatus === "stale" || refreshStatus === "unavailable") {
    return "Current activity unavailable";
  }
  if (!activity) return "Gathering samples…";
  return currentKindLabel(activity.currentKind, activity.probeStatus);
}

export type ActivityPeriodLineInput = {
  windowLabel: string | null;
  activityRange: string | null;
  activityKind: string;
  stale: boolean;
};

/**
 * Single-line period and presence summary under Your day.
 * Preserves Last known and distinct probe/refresh states across fresh, stale,
 * loading, and unavailable views.
 */
export function formatActivityPeriodLine({
  windowLabel,
  activityRange,
  activityKind,
  stale
}: ActivityPeriodLineInput): string {
  const period = activityRange?.trim() || windowLabel?.trim() || "Last 24 hours";
  return `${period}${stale ? " · Last known" : ""} · ${activityKind}`;
}

export type DeveloperActivityRefreshPresentation = {
  lifecycle: string;
  refreshError: string | null;
};

/** Refresh failures outrank the probe status retained in a last-known payload. */
export function developerActivityRefreshPresentation(
  refresh: RefreshState<Pick<TodayActivity, "probeStatus">>
): DeveloperActivityRefreshPresentation {
  if (refresh.status === "stale") {
    return { lifecycle: "Refresh stale", refreshError: refresh.error };
  }
  if (refresh.status === "unavailable") {
    return { lifecycle: "Refresh unavailable", refreshError: refresh.error };
  }
  if (refresh.status === "loading") {
    return { lifecycle: "Connecting", refreshError: null };
  }

  const lifecycle =
    refresh.data.probeStatus === "pending"
      ? "Pending"
      : refresh.data.probeStatus === "available"
        ? "Available"
        : "Failed";
  return { lifecycle, refreshError: null };
}

/**
 * Secondary line under the deep-work count.
 * Does not repeat the count already shown as the primary figure.
 */
export function deepBlockCaption(count: number, minSeconds: number): string {
  const threshold = formatActivityDuration(minSeconds);
  if (count === 0) return `None yet · ≥${threshold} continuous`;
  return `≥${threshold} continuous`;
}

/** Privacy and threshold footnote under the strip. */
export function activityFootnote(afkThresholdSeconds: number): string {
  return `Presence only; nothing is keylogged · away after ${formatActivityDuration(
    afkThresholdSeconds
  )} idle.`;
}

/** Loading copy before the first native summary arrives. */
export function todayLoadingCaption(): string {
  return "Collecting presence samples from this session…";
}

/** Calm consumer error copy. Technical details stay in developer diagnostics. */
export function todayErrorCaption(_error: string | null): string {
  return "Your day is unavailable right now. The break timer is unaffected.";
}

/** Calm warning adjacent to retained figures after a transport refresh failure. */
export function todayStaleCaption(_error: string | null): string {
  return "Current activity is unavailable; last known summary shown. The break timer is unaffected.";
}

/**
 * True when the window has no classified active or away time yet.
 * Unknown-only windows still show the card structure with empty-feeling totals.
 */
export function isActivityWindowEmpty(
  activity: Pick<TodayActivity, "activeSeconds" | "afkSeconds">
): boolean {
  return activity.activeSeconds <= 0 && activity.afkSeconds <= 0;
}

/**
 * A fresh local history needs one classified minute before its totals and
 * mostly-empty 24-hour strip become useful. Probe failures stay distinct and
 * must never be presented as ordinary startup.
 */
export function isActivityWindowStarting(
  activity: Pick<TodayActivity, "activeSeconds" | "afkSeconds" | "probeStatus">
): boolean {
  const { activeSeconds, afkSeconds, probeStatus } = activity;
  if (probeStatus !== "available") return false;
  if (!Number.isFinite(activeSeconds) || !Number.isFinite(afkSeconds)) return false;
  if (activeSeconds < 0 || afkSeconds < 0) return false;
  return activeSeconds + afkSeconds < INITIAL_SUMMARY_SECONDS;
}

/**
 * Accessible description of the strip: active vs AFK presence across buckets.
 */
export function stripAriaLabel(
  activity: Pick<TodayActivity, "strip" | "windowLabel">,
  refreshStatus: RefreshStatus = "fresh"
): string {
  const context =
    refreshStatus === "stale"
      ? `${activity.windowLabel}, last known`
      : activity.windowLabel;
  const buckets = activity.strip;
  if (buckets.length === 0) {
    return `${context}: no activity samples yet`;
  }
  const activeBuckets = buckets.filter((bucket) => bucket.activeRatio >= 0.5).length;
  const afkBuckets = buckets.filter(
    (bucket) => bucket.afkRatio >= 0.5 && bucket.activeRatio < 0.5
  ).length;
  return `${context}: ${activeBuckets} mostly-active and ${afkBuckets} mostly-away half-hour blocks`;
}

/** Visible endpoint for the strip; retained buckets must not end at "now". */
export function stripEndpointLabel(refreshStatus: RefreshStatus): string {
  return refreshStatus === "stale" ? "last known" : "now";
}

/** Height factor 0–1 for the active bar in a strip bucket. */
export function stripActiveHeight(bucket: StripBucket): number {
  if (!Number.isFinite(bucket.activeRatio)) return 0;
  return Math.min(1, Math.max(0, bucket.activeRatio));
}

/** Height factor 0–1 for the AFK bar in a strip bucket. */
export function stripAfkHeight(bucket: StripBucket): number {
  if (!Number.isFinite(bucket.afkRatio)) return 0;
  return Math.min(1, Math.max(0, bucket.afkRatio));
}

/** Hours between labeled ticks on the strip's time axis. */
const AXIS_HOUR_STEP = 4;
/** Above this percent a label would collide with the "now" anchor. */
const AXIS_LABEL_LIMIT = 94;
/** Below this percent a label, centered on its tick, would overflow the strip's left edge. */
const AXIS_LABEL_FLOOR = 2;
/** Defensive bound so an absurd window cannot spin the hour walk. */
const AXIS_MAX_STEPS = 400;

/** One labeled hour on the activity strip's time axis. */
export type StripAxisTick = {
  /** Epoch milliseconds of the labeled hour. */
  timestampMs: number;
  /** Position across the strip, 0-100, measured from the window start. */
  positionPercent: number;
  /** Localized hour, e.g. "4 PM" or "16". */
  label: string;
  /** False when the label is suppressed so it cannot collide with "now". */
  showLabel: boolean;
  /** True on the single tick marking where the reader's day begins. */
  isDayStart: boolean;
};

/**
 * Round-hour ticks across the rolling strip window, newest at 100%.
 *
 * Walks local wall-clock hours rather than fixed millisecond offsets so the
 * labels stay on the hour across daylight-saving transitions, when the window
 * holds 23 or 25 hours.
 */
export function stripAxisTicks(
  windowSeconds: number,
  nowMs: number,
  dayStartHour: number | null = null
): StripAxisTick[] {
  if (!Number.isFinite(windowSeconds) || windowSeconds <= 0) return [];
  if (!Number.isFinite(nowMs)) return [];

  const dayStart =
    typeof dayStartHour === "number" &&
    Number.isInteger(dayStartHour) &&
    dayStartHour >= 0 &&
    dayStartHour < 24
      ? dayStartHour
      : null;

  const windowMs = windowSeconds * 1_000;
  const startMs = nowMs - windowMs;
  const hourLabel = new Intl.DateTimeFormat([], { hour: "numeric" });
  const ticks: StripAxisTick[] = [];

  const cursor = new Date(startMs);
  cursor.setMinutes(0, 0, 0);
  if (cursor.getTime() < startMs) cursor.setHours(cursor.getHours() + 1);

  for (let step = 0; step < AXIS_MAX_STEPS && cursor.getTime() < nowMs; step += 1) {
    const hour = cursor.getHours();
    // Each local hour appears at most once per 24 hours, so a day window flags
    // exactly one tick. A longer window legitimately spans several days and
    // flags one per day; that is not a duplicate to be resolved.
    const isDayStart = dayStart !== null && hour === dayStart;
    if (hour % AXIS_HOUR_STEP === 0 || isDayStart) {
      const timestampMs = cursor.getTime();
      const positionPercent = ((timestampMs - startMs) / windowMs) * 100;
      // The four-hour grid is normally its own collision guard: neighboring
      // labels are always four hours apart, wider than any label glyph. An
      // off-grid day start breaks that assumption when it lands one hour from
      // a grid tick (e.g. day start 9 next to grid tick 8), so the two labels
      // would overlap. The day-start label is the one the reader deliberately
      // chose, so its grid-tick neighbor loses its label instead. Adjacency
      // wraps around midnight (hour 0 is adjacent to a day start of 23).
      const hourGap = dayStart === null ? -1 : Math.abs(hour - dayStart);
      const crowdedByDayStart =
        dayStart !== null &&
        dayStart % AXIS_HOUR_STEP !== 0 &&
        !isDayStart &&
        (hourGap === 1 || hourGap === 23);
      ticks.push({
        timestampMs,
        positionPercent,
        label: hourLabel.format(cursor),
        showLabel:
          positionPercent >= AXIS_LABEL_FLOOR &&
          positionPercent <= AXIS_LABEL_LIMIT &&
          !crowdedByDayStart,
        isDayStart
      });
    }
    cursor.setHours(cursor.getHours() + 1);
  }

  return ticks;
}
