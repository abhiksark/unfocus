import { describe, expect, test } from "bun:test";
import {
  describeSwitchRhythm,
  focusSwitchCaption,
  focusSwitchRefreshCaption,
  focusSwitchRhythmOpacity,
  focusSwitchStemHeight,
  formatAverageSwitchCadence,
  formatFocusSwitchCount,
  formatFocusSwitchRate,
  weekFocusSwitchCaption,
  type FocusSwitchSummary
} from "./focus-switches";
import {
  refreshFailed,
  refreshLoading,
  refreshSucceeded,
  refreshUnavailable
} from "./refresh-state";

function summary(overrides: Partial<FocusSwitchSummary> = {}): FocusSwitchSummary {
  return {
    windowLabel: "Last 24 hours",
    windowSeconds: 86_400,
    lastDaySwitches: 0,
    lastWeekSwitches: 0,
    probeAvailable: true,
    ...overrides
  };
}

describe("focus-switches", () => {
  test("formats counts cleanly for singular, plural, and invalid values", () => {
    expect(formatFocusSwitchCount(0)).toBe("0 switches");
    expect(formatFocusSwitchCount(1)).toBe("1 switch");
    expect(formatFocusSwitchCount(24)).toBe("24 switches");
    expect(formatFocusSwitchCount(-3)).toBe("0 switches");
    expect(formatFocusSwitchCount(Number.NaN)).toBe("0 switches");
  });

  test("omits hourly rate until at least 15 active minutes exist", () => {
    expect(formatFocusSwitchRate(10, 14 * 60)).toBeNull();
    expect(formatFocusSwitchRate(0, 3_600)).toBeNull();
    expect(formatFocusSwitchRate(18, 3_600)).toBe("~18/active hr");
    expect(formatFocusSwitchRate(12, 7_200)).toBe("~6/active hr");
  });

  test("distinguishes probe-unavailable from normal zero state", () => {
    expect(focusSwitchCaption(summary({ probeAvailable: false, lastDaySwitches: 0 }))).toContain(
      "unavailable"
    );
    expect(focusSwitchCaption(summary({ probeAvailable: false, lastDaySwitches: 5 }))).toContain(
      "earlier switches"
    );
    expect(focusSwitchCaption(summary({ probeAvailable: true, lastDaySwitches: 0 }))).toContain(
      "no titles or apps"
    );
  });

  test("formats seven-day context and refresh captions", () => {
    expect(weekFocusSwitchCaption(summary({ lastWeekSwitches: 0 }))).toBe("");
    expect(weekFocusSwitchCaption(summary({ lastWeekSwitches: 1 }))).toBe(
      "1 switch in the last seven days."
    );
    expect(weekFocusSwitchCaption(summary({ lastWeekSwitches: 42 }))).toBe(
      "42 switches in the last seven days."
    );

    expect(focusSwitchRefreshCaption(refreshLoading())).toContain("Reading");
    expect(focusSwitchRefreshCaption(refreshUnavailable("backend down"))).toContain(
      "timer is unaffected"
    );
    expect(
      focusSwitchRefreshCaption(
        refreshFailed(refreshSucceeded(summary({ lastDaySwitches: 4 }), 1_000), "timeout")
      )
    ).toContain("last known");
  });

  test("maps switch counts to calm monotonic rhythm opacities normalized by window length", () => {
    expect(focusSwitchRhythmOpacity(0, 30)).toBe(0);
    expect(focusSwitchRhythmOpacity(2, 30)).toBeGreaterThan(0);
    expect(focusSwitchRhythmOpacity(8, 30)).toBeGreaterThan(focusSwitchRhythmOpacity(2, 30));
    expect(focusSwitchRhythmOpacity(16, 30)).toBeGreaterThan(focusSwitchRhythmOpacity(8, 30));
    expect(focusSwitchRhythmOpacity(30, 30)).toBeGreaterThan(focusSwitchRhythmOpacity(16, 30));
    // 16 switches in 60 min matches 8 switches in 30 min
    expect(focusSwitchRhythmOpacity(16, 60)).toBe(focusSwitchRhythmOpacity(8, 30));
  });

  test("formats human-readable average switch cadence", () => {
    expect(formatAverageSwitchCadence(1, 3_600)).toBeNull();
    expect(formatAverageSwitchCadence(10, 10 * 60)).toBeNull();
    expect(formatAverageSwitchCadence(60, 1_800)).toBe("<1m avg");
    expect(formatAverageSwitchCadence(12, 3_600)).toBe("~5m avg");
  });

  test("computes calm proportional stem heights with a floor for quiet days", () => {
    expect(focusSwitchStemHeight(0, 20, 30)).toBe(0);
    // Quiet day (max 2) stays low rather than stretching to 100%
    expect(focusSwitchStemHeight(2, 2, 30)).toBeLessThan(30);
    // Peak on an active day reaches 100%
    expect(focusSwitchStemHeight(24, 24, 30)).toBe(100);
  });

  test("describes steadiest and busiest active intervals when contrast is meaningful", () => {
    const base = Date.parse("2026-08-15T09:00:00Z");
    const halfHour = 30 * 60 * 1_000;
    const summaryLine = describeSwitchRhythm([
      { startMs: base, endMs: base + halfHour, active: 0.9, focusSwitches: 2 },
      { startMs: base + halfHour, endMs: base + 2 * halfHour, active: 0.85, focusSwitches: 6 },
      { startMs: base + 2 * halfHour, endMs: base + 3 * halfHour, active: 0.8, focusSwitches: 18 }
    ]);
    expect(summaryLine).toContain("Steadiest around");
    expect(summaryLine).toContain("2 switches");
    expect(summaryLine).toContain("Most switching around");
    expect(summaryLine).toContain("18 switches");

    // Flat rhythm stays silent rather than inventing a contrast
    expect(
      describeSwitchRhythm([
        { startMs: base, endMs: base + halfHour, active: 0.9, focusSwitches: 4 },
        { startMs: base + halfHour, endMs: base + 2 * halfHour, active: 0.9, focusSwitches: 5 },
        { startMs: base + 2 * halfHour, endMs: base + 3 * halfHour, active: 0.9, focusSwitches: 5 }
      ])
    ).toBeNull();
  });
});
