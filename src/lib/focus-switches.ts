/**
 * Observe-only focus-switch summary formatting (no app names, titles, or scores).
 */

import type { RefreshState } from "./refresh-state";
import { formatActivityDuration } from "./today-activity";

export type FocusSwitchSummary = {
  windowLabel: string;
  windowSeconds: number;
  lastDaySwitches: number;
  lastWeekSwitches: number;
  probeAvailable: boolean;
};

/** Format a calm count string for focus switches. */
export function formatFocusSwitchCount(count: number): string {
  const safe = Number.isFinite(count) && count > 0 ? Math.floor(count) : 0;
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
  const total =
    Number.isFinite(summary.lastWeekSwitches) && summary.lastWeekSwitches > 0
      ? Math.floor(summary.lastWeekSwitches)
      : 0;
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
