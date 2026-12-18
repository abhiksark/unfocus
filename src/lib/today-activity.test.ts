import { describe, expect, test } from "bun:test";
import {
  activityFootnote,
  activityStatusCaption,
  currentKindLabel,
  deepBlockCaption,
  developerActivityRefreshPresentation,
  formatActivityDuration,
  formatActivityPeriodLine,
  isActivityWindowEmpty,
  isActivityWindowStarting,
  stripActiveHeight,
  stripAfkHeight,
  stripAriaLabel,
  stripAxisTicks,
  stripEndpointLabel,
  todayErrorCaption,
  todayLoadingCaption,
  todayStaleCaption,
  type TodayActivity
} from "./today-activity";
import {
  refreshDisplayAsOfMs,
  refreshFailed,
  refreshSucceeded,
  refreshUnavailable,
  type RefreshState
} from "./refresh-state";

function sample(partial: Partial<TodayActivity> = {}): TodayActivity {
  return {
    windowLabel: "Last 24 hours",
    windowSeconds: 86_400,
    activeSeconds: 3_600,
    afkSeconds: 1_800,
    unknownSeconds: 80_000,
    longestActiveSeconds: 2_700,
    deepBlockCount: 2,
    deepBlockMinSeconds: 25 * 60,
    afkThresholdSeconds: 5 * 60,
    currentKind: "active",
    probeStatus: "available",
    strip: [
      { activeRatio: 0.8, afkRatio: 0.1 },
      { activeRatio: 0.2, afkRatio: 0.7 },
      { activeRatio: 0, afkRatio: 0 }
    ],
    ...partial
  };
}

describe("today activity presentation", () => {
  test("formats durations for dashboard stats", () => {
    expect(formatActivityDuration(0)).toBe("0m");
    expect(formatActivityDuration(0.5)).toBe("<1m");
    expect(formatActivityDuration(59)).toBe("<1m");
    expect(formatActivityDuration(60)).toBe("1m");
    expect(formatActivityDuration(3_600)).toBe("1h");
    expect(formatActivityDuration(3_720)).toBe("1h 2m");
    expect(formatActivityDuration(-1)).toBe("—");
  });

  test("labels current kind with distinct pending, available, and failed states", () => {
    expect(currentKindLabel("active", "available")).toBe("At the keyboard");
    expect(currentKindLabel("afk", "available")).toBe("Away from the keyboard");
    expect(currentKindLabel("unknown", "available")).toBe(
      "Waiting for presence samples"
    );
    expect(currentKindLabel(null, "available")).toBe("Waiting for presence samples");
    expect(currentKindLabel("active", "pending")).toBe("Checking presence");
    expect(currentKindLabel(null, "pending")).toBe("Checking presence");
    expect(currentKindLabel("active", "failed")).toBe("Presence probe unavailable");
    expect(currentKindLabel(null, "failed")).toBe("Presence probe unavailable");
  });

  test("never presents stale activity classification as live", () => {
    const activity = sample({ currentKind: "active" });
    expect(activityStatusCaption(activity, "fresh")).toBe("At the keyboard");
    expect(activityStatusCaption(activity, "stale")).toBe(
      "Current activity unavailable"
    );
    expect(activityStatusCaption(null, "unavailable")).toBe(
      "Current activity unavailable"
    );
    expect(activityStatusCaption(null, "loading")).toBe("Gathering samples…");
  });

  test("gives developer refresh state precedence through fresh to stale to fresh", () => {
    let refresh: RefreshState<TodayActivity> = refreshSucceeded(
      sample({ probeStatus: "available" })
    );
    expect(developerActivityRefreshPresentation(refresh)).toEqual({
      lifecycle: "Available",
      refreshError: null
    });

    refresh = refreshFailed(refresh, "/private/config: activity IPC failed");
    expect(developerActivityRefreshPresentation(refresh)).toEqual({
      lifecycle: "Refresh stale",
      refreshError: "/private/config: activity IPC failed"
    });

    refresh = refreshSucceeded(sample({ probeStatus: "pending" }));
    expect(developerActivityRefreshPresentation(refresh)).toEqual({
      lifecycle: "Pending",
      refreshError: null
    });
  });

  test("presents an unavailable developer refresh with its technical error", () => {
    const refresh = refreshUnavailable<TodayActivity>(
      "get_today_activity command unavailable"
    );

    expect(developerActivityRefreshPresentation(refresh)).toEqual({
      lifecycle: "Refresh unavailable",
      refreshError: "get_today_activity command unavailable"
    });
  });

  test("describes deep blocks without repeating the count", () => {
    expect(deepBlockCaption(0, 25 * 60)).toBe("None yet · ≥25m continuous");
    expect(deepBlockCaption(1, 25 * 60)).toBe("≥25m continuous");
    expect(deepBlockCaption(3, 25 * 60)).toBe("≥25m continuous");
  });

  test("formats a single-line period header across fresh, stale, probe-failed, and loading states", () => {
    expect(
      formatActivityPeriodLine({
        windowLabel: "Last 24 hours",
        activityRange: "Dec 15, 6:00 PM – Dec 16, 6:00 PM",
        activityKind: "At the keyboard",
        stale: false
      })
    ).toBe("Dec 15, 6:00 PM – Dec 16, 6:00 PM · At the keyboard");

    expect(
      formatActivityPeriodLine({
        windowLabel: "Last 24 hours",
        activityRange: "Dec 15, 6:00 PM – Dec 16, 6:00 PM",
        activityKind: "Current activity unavailable",
        stale: true
      })
    ).toBe("Dec 15, 6:00 PM – Dec 16, 6:00 PM · Last known · Current activity unavailable");

    expect(
      formatActivityPeriodLine({
        windowLabel: "Last 24 hours",
        activityRange: "Dec 15, 6:00 PM – Dec 16, 6:00 PM",
        activityKind: "Presence probe unavailable",
        stale: false
      })
    ).toBe("Dec 15, 6:00 PM – Dec 16, 6:00 PM · Presence probe unavailable");

    expect(
      formatActivityPeriodLine({
        windowLabel: "Last 24 hours",
        activityRange: "",
        activityKind: "Current activity unavailable",
        stale: true
      })
    ).toBe("Last 24 hours · Last known · Current activity unavailable");

    expect(
      formatActivityPeriodLine({
        windowLabel: null,
        activityRange: null,
        activityKind: "Gathering samples…",
        stale: false
      })
    ).toBe("Last 24 hours · Gathering samples…");
  });

  test("keeps the privacy footnote observational", () => {
    expect(activityFootnote(5 * 60)).toContain("nothing is keylogged");
    expect(activityFootnote(5 * 60)).toContain("5m");
    expect(activityFootnote(5 * 60)).not.toMatch(/streak|score|badge/i);
  });

  test("keeps the privacy footnote concise on a single observational line", () => {
    expect(activityFootnote(5 * 60)).toBe(
      "Presence only; nothing is keylogged · away after 5m idle."
    );
  });

  test("distinguishes calm stale and unavailable captions without technical errors", () => {
    expect(todayLoadingCaption()).toContain("Collecting");
    expect(todayErrorCaption(null)).toContain("unavailable right now");
    expect(todayErrorCaption(null)).toContain("unaffected");
    expect(todayStaleCaption("/private/path: permission denied")).toBe(
      "Current activity is unavailable; last known summary shown. The break timer is unaffected."
    );
    expect(todayErrorCaption("/private/path: permission denied")).not.toContain(
      "permission denied"
    );
    expect(todayStaleCaption("/private/path: permission denied")).not.toContain(
      "permission denied"
    );
    const longError = todayErrorCaption("x".repeat(200));
    expect(longError.length).toBeLessThan(120);
    expect(longError).toContain("unaffected");
  });

  test("detects an empty classified window", () => {
    expect(isActivityWindowEmpty(sample({ activeSeconds: 0, afkSeconds: 0 }))).toBe(true);
    expect(isActivityWindowEmpty(sample({ activeSeconds: 1, afkSeconds: 0 }))).toBe(false);
  });

  test("keeps the first classified minute in a distinct startup state", () => {
    expect(
      isActivityWindowStarting(sample({ activeSeconds: 20, afkSeconds: 39 }))
    ).toBe(true);
    expect(
      isActivityWindowStarting(sample({ activeSeconds: 20, afkSeconds: 40 }))
    ).toBe(false);
    expect(
      isActivityWindowStarting(
        sample({ activeSeconds: 0, afkSeconds: 0, probeStatus: "pending" })
      )
    ).toBe(false);
    expect(
      isActivityWindowStarting(
        sample({ activeSeconds: 0, afkSeconds: 0, probeStatus: "failed" })
      )
    ).toBe(false);
    expect(
      isActivityWindowStarting(sample({ activeSeconds: Number.NaN, afkSeconds: 0 }))
    ).toBe(false);
  });

  test("builds a calm strip aria label and marks retained data as last known", () => {
    expect(stripAriaLabel(sample())).toBe(
      "Last 24 hours: 1 mostly-active and 1 mostly-away half-hour blocks"
    );
    expect(stripAriaLabel(sample(), "stale")).toBe(
      "Last 24 hours, last known: 1 mostly-active and 1 mostly-away half-hour blocks"
    );
    expect(stripAriaLabel(sample({ strip: [] }))).toBe(
      "Last 24 hours: no activity samples yet"
    );
    expect(stripEndpointLabel("fresh")).toBe("now");
    expect(stripEndpointLabel("stale")).toBe("last known");
  });

  test("anchors stale strip ticks to capture time and moves again after fresh success", () => {
    const capturedAt = new Date(2026, 0, 2, 12, 37).getTime();
    const stale = refreshFailed(refreshSucceeded(sample(), capturedAt), "IPC failed");
    const first = stripAxisTicks(
      24 * 60 * 60,
      refreshDisplayAsOfMs(stale, capturedAt + 2_000),
      9
    );
    const repeated = stripAxisTicks(
      24 * 60 * 60,
      refreshDisplayAsOfMs(stale, capturedAt + 60_000),
      9
    );
    const freshAt = capturedAt + 120_000;
    const fresh = refreshSucceeded(sample(), freshAt);

    expect(repeated).toEqual(first);
    expect(refreshDisplayAsOfMs(stale, capturedAt + 60_000)).toBe(capturedAt);
    expect(refreshDisplayAsOfMs(fresh, freshAt)).toBe(freshAt);
  });

  test("clamps strip bar heights", () => {
    expect(stripActiveHeight({ activeRatio: 1.4, afkRatio: 0 })).toBe(1);
    expect(stripAfkHeight({ activeRatio: 0, afkRatio: -0.2 })).toBe(0);
    expect(stripActiveHeight({ activeRatio: 0.5, afkRatio: 0.5 })).toBe(0.5);
  });
});

describe("stripAxisTicks", () => {
  const DAY_SECONDS = 86_400;
  // Mid-January carries no daylight-saving transition in common zones, so the
  // tick count is the same in CI (UTC) and on a developer machine.
  const JANUARY_NOON_MS = Date.parse("2026-01-15T12:00:00Z");

  test("marks six four-hour ticks across a day window", () => {
    expect(stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS)).toHaveLength(6);
  });

  test("lands every tick on a four-hour local boundary", () => {
    for (const tick of stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS)) {
      const at = new Date(tick.timestampMs);
      expect(at.getHours() % 4).toBe(0);
      expect(at.getMinutes()).toBe(0);
      expect(at.getSeconds()).toBe(0);
    }
  });

  test("orders ticks left to right inside the window", () => {
    const ticks = stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS);
    const startMs = JANUARY_NOON_MS - DAY_SECONDS * 1_000;
    let previous = -1;
    for (const tick of ticks) {
      expect(tick.positionPercent).toBeGreaterThan(previous);
      previous = tick.positionPercent;
      expect(tick.positionPercent).toBeGreaterThanOrEqual(0);
      expect(tick.positionPercent).toBeLessThanOrEqual(100);
      expect(tick.timestampMs).toBeGreaterThanOrEqual(startMs);
      expect(tick.timestampMs).toBeLessThan(JANUARY_NOON_MS);
    }
  });

  test("suppresses a label that would collide with the now anchor", () => {
    const base = stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS);
    const lastBoundaryMs = base[base.length - 1].timestampMs;
    // Ending the window 30 minutes past a boundary puts that tick at ~97.9%.
    const ticks = stripAxisTicks(DAY_SECONDS, lastBoundaryMs + 30 * 60 * 1_000);
    const final = ticks[ticks.length - 1];

    expect(final.timestampMs).toBe(lastBoundaryMs);
    expect(final.positionPercent).toBeGreaterThan(94);
    expect(final.showLabel).toBe(false);
    expect(ticks.filter((tick) => tick.showLabel)).toHaveLength(ticks.length - 1);
  });

  test("suppresses a label that would overflow the strip's left edge", () => {
    const base = stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS);
    const firstBoundaryMs = base[0].timestampMs;
    // Starting the window exactly on an hour boundary puts that tick at ~0%.
    const ticks = stripAxisTicks(DAY_SECONDS, firstBoundaryMs + DAY_SECONDS * 1_000);
    const first = ticks[0];

    expect(first.timestampMs).toBe(firstBoundaryMs);
    expect(first.positionPercent).toBeLessThan(2);
    expect(first.showLabel).toBe(false);
    expect(ticks).toContain(first);
  });

  test("walks local wall-clock hours across daylight-saving transitions", () => {
    const previousTz = process.env.TZ;
    process.env.TZ = "America/New_York";
    try {
      const assertHourWalk = (ticks: ReturnType<typeof stripAxisTicks>) => {
        expect(ticks.length).toBeGreaterThan(0);
        const seen = new Set<number>();
        for (const tick of ticks) {
          expect(tick.positionPercent).toBeGreaterThanOrEqual(0);
          expect(tick.positionPercent).toBeLessThanOrEqual(100);
          const at = new Date(tick.timestampMs);
          expect(at.getHours() % 4).toBe(0);
          expect(at.getMinutes()).toBe(0);
          seen.add(tick.timestampMs);
        }
        expect(seen.size).toBe(ticks.length);
      };

      // Spring forward: 2026-03-08 02:00 EST jumps to 03:00 EDT (a 23-hour day).
      const springForwardNowMs = new Date(2026, 2, 9, 12, 0, 0).getTime();
      assertHourWalk(stripAxisTicks(48 * 60 * 60, springForwardNowMs));

      // Fall back: 2026-11-01 02:00 EDT repeats as 02:00 EST (a 25-hour day).
      const fallBackNowMs = new Date(2026, 10, 2, 12, 0, 0).getTime();
      assertHourWalk(stripAxisTicks(48 * 60 * 60, fallBackNowMs));
    } finally {
      if (previousTz === undefined) delete process.env.TZ;
      else process.env.TZ = previousTz;
    }
  });

  test("returns nothing for an unusable window or clock", () => {
    expect(stripAxisTicks(0, JANUARY_NOON_MS)).toEqual([]);
    expect(stripAxisTicks(-1, JANUARY_NOON_MS)).toEqual([]);
    expect(stripAxisTicks(Number.NaN, JANUARY_NOON_MS)).toEqual([]);
    expect(stripAxisTicks(DAY_SECONDS, Number.NaN)).toEqual([]);
    expect(stripAxisTicks(DAY_SECONDS, Number.POSITIVE_INFINITY)).toEqual([]);
  });

  test("labels every tick with localized text", () => {
    for (const tick of stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS)) {
      expect(tick.label.length).toBeGreaterThan(0);
    }
  });

  test("marks no tick as the day start by default", () => {
    for (const tick of stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS)) {
      expect(tick.isDayStart).toBe(false);
    }
  });

  test("marks exactly one tick for the chosen day start", () => {
    // 6 is not divisible by 4, so this adds a tick rather than flagging one.
    const ticks = stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS, 6);
    const marked = ticks.filter((tick) => tick.isDayStart);

    expect(marked).toHaveLength(1);
    expect(new Date(marked[0].timestampMs).getHours()).toBe(6);
    expect(ticks).toHaveLength(7);
  });

  test("flags the existing tick when the day start is already on the grid", () => {
    // 8 is divisible by 4, so the hour must be flagged, never duplicated.
    const ticks = stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS, 8);
    const atEight = ticks.filter((tick) => new Date(tick.timestampMs).getHours() === 8);

    expect(atEight).toHaveLength(1);
    expect(atEight[0].isDayStart).toBe(true);
    expect(ticks).toHaveLength(6);
  });

  test("keeps ticks ordered when the day start is added", () => {
    const ticks = stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS, 6);
    let previous = -1;
    for (const tick of ticks) {
      expect(tick.positionPercent).toBeGreaterThan(previous);
      previous = tick.positionPercent;
    }
  });

  test("suppresses the day-start label at an edge but keeps the tick", () => {
    const base = stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS, 6);
    const dayStartMs = base.find((tick) => tick.isDayStart)!.timestampMs;
    // A window starting exactly on the day start puts it at 0%.
    const ticks = stripAxisTicks(DAY_SECONDS, dayStartMs + DAY_SECONDS * 1_000, 6);
    const marked = ticks.find((tick) => tick.isDayStart)!;

    expect(marked.positionPercent).toBeLessThan(2);
    expect(marked.showLabel).toBe(false);
  });

  test("ignores a day start that is not a whole hour of the day", () => {
    for (const hour of [-1, 24, 6.5, Number.NaN]) {
      const ticks = stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS, hour);
      expect(ticks.filter((tick) => tick.isDayStart)).toHaveLength(0);
      expect(ticks).toHaveLength(6);
    }
  });

  test("flags one day start per day in a longer window", () => {
    const ticks = stripAxisTicks(48 * 60 * 60, JANUARY_NOON_MS, 6);
    const marked = ticks.filter((tick) => tick.isDayStart);

    expect(marked).toHaveLength(2);
    for (const tick of marked) {
      expect(new Date(tick.timestampMs).getHours()).toBe(6);
    }
    expect(marked[0].positionPercent).toBeLessThan(marked[1].positionPercent);
  });

  test("suppresses the grid tick label next to an off-grid day start one hour away", () => {
    // 9 is one hour off the four-hour grid tick at 8, so the two labels would
    // otherwise collide. The day-start label at 9 wins; the grid tick at 8
    // keeps its rule but loses its label.
    const ticks = stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS, 9);
    const adjacentPair = ticks.filter((tick) => {
      const hour = new Date(tick.timestampMs).getHours();
      return hour === 8 || hour === 9;
    });

    expect(adjacentPair).toHaveLength(2);
    const labeled = adjacentPair.filter((tick) => tick.showLabel);
    expect(labeled).toHaveLength(1);
    expect(labeled[0].isDayStart).toBe(true);
  });

  test("does not suppress labels for crowding when the day start is two hours from the grid", () => {
    // 6 sits two hours from the nearest grid ticks (4 and 8), clear of the
    // one-hour collision distance, so nothing should be suppressed on that basis.
    const ticks = stripAxisTicks(DAY_SECONDS, JANUARY_NOON_MS, 6);
    for (const tick of ticks) {
      const insideEdgeGuards = tick.positionPercent >= 2 && tick.positionPercent <= 94;
      if (insideEdgeGuards) {
        expect(tick.showLabel).toBe(true);
      }
    }
  });
});
