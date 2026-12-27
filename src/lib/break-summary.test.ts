import { describe, expect, test } from "bun:test";
import {
  breakErrorCaption,
  breakLoadingCaption,
  breakOutcomeStats,
  breakRefreshCaption,
  breakStaleCaption,
  breakSummaryCaption,
  dashboardBreakStats,
  isBreakDayEmpty,
  weekBreakCaption,
  type BreakSummary
} from "./break-summary";

function sample(partial: Partial<BreakSummary> = {}): BreakSummary {
  return {
    windowLabel: "Last 24 hours",
    windowSeconds: 86_400,
    scheduledShown: 0,
    naturalIdle: 0,
    fullscreenSuppress: 0,
    manualTakeBreak: 0,
    scheduledSkipped: 0,
    scheduledPostponed: 0,
    endedEarly: 0,
    weekScheduledShown: 0,
    weekNaturalIdle: 0,
    weekFullscreenSuppress: 0,
    weekManualTakeBreak: 0,
    weekScheduledSkipped: 0,
    weekScheduledPostponed: 0,
    weekEndedEarly: 0,
    ...partial
  };
}

describe("break summary presentation", () => {
  test("describes empty windows once without gamification", () => {
    expect(isBreakDayEmpty(sample())).toBe(true);
    expect(breakSummaryCaption(sample())).toBe(
      "No break outcomes in the last seven days."
    );
    expect(weekBreakCaption(sample())).toBe("");
  });

  test("distinguishes an empty day when the week has outcomes", () => {
    const summary = sample({ weekScheduledShown: 2 });
    expect(breakSummaryCaption(summary)).toBe("No break outcomes in the last day.");
    expect(weekBreakCaption(summary)).toBe("2 outcomes in the last seven days.");
  });

  test("does not re-list counts when the day has outcomes", () => {
    const summary = sample({
      scheduledShown: 2,
      naturalIdle: 1,
      manualTakeBreak: 1,
      fullscreenSuppress: 3
    });
    expect(isBreakDayEmpty(summary)).toBe(false);
    expect(breakSummaryCaption(summary)).toBe("Stored only on this device.");
    expect(breakSummaryCaption(summary)).not.toMatch(/\d+ rests? shown/);
  });

  test("shows choices about a break only once one was made", () => {
    const labels = (summary: BreakSummary) =>
      dashboardBreakStats(summary).map((stat) => stat.label);
    const outcomes = ["Scheduled", "Idle at break time", "Started by you", "Held for fullscreen"];
    expect(labels(sample())).toEqual(outcomes);
    expect(labels(sample({ scheduledSkipped: 1, endedEarly: 2 }))).toEqual([
      ...outcomes,
      "Skipped",
      "Ended early"
    ]);
    expect(isBreakDayEmpty(sample({ scheduledSkipped: 1 }))).toBe(false);
  });

  test("counts each break once in the week even when it was moved and ended early", () => {
    expect(
      weekBreakCaption(
        sample({
          weekScheduledShown: 1,
          weekScheduledPostponed: 1,
          weekEndedEarly: 1,
          weekScheduledSkipped: 1
        })
      )
    ).toBe("2 outcomes in the last seven days.");
  });

  test("exposes stable stats with calm hints", () => {
    const stats = breakOutcomeStats(
      sample({ scheduledShown: 2, naturalIdle: 0, manualTakeBreak: 1, fullscreenSuppress: 0 })
    );
    expect(stats.map((stat) => stat.label)).toEqual([
      "Scheduled",
      "Idle at break time",
      "Started by you",
      "Held for fullscreen",
      "Skipped",
      "Moved later",
      "Ended early"
    ]);
    expect(stats.find((stat) => stat.kind === "scheduledShown")?.count).toBe(2);
    expect(stats.find((stat) => stat.kind === "naturalIdle")?.count).toBe(0);
    expect(stats.every((stat) => stat.hint.length > 0)).toBe(true);
    expect(stats.map((stat) => stat.hint).join(" ")).not.toMatch(/streak|score|badge/i);
  });

  test("summarizes the week without scores", () => {
    expect(
      weekBreakCaption(
        sample({
          weekScheduledShown: 4,
          weekNaturalIdle: 2,
          weekManualTakeBreak: 1
        })
      )
    ).toBe("7 outcomes in the last seven days.");
  });

  test("gives stale and unavailable errors precedence over fresh captions", () => {
    const summary = sample({ scheduledShown: 2 });
    expect(breakRefreshCaption({ status: "fresh", data: summary, error: null, asOfMs: 1_000 })).toBe(
      "Stored only on this device."
    );
    expect(
      breakRefreshCaption({
        status: "stale",
        data: summary,
        error: "private path",
        asOfMs: 1_000
      })
    ).toBe(
      "Break outcomes are unavailable; last known summary shown. The break timer is unaffected."
    );
    expect(
      breakRefreshCaption({
        status: "unavailable",
        data: null,
        error: "private path",
        asOfMs: null
      })
    ).toBe("Break outcomes are unavailable right now. The break timer is unaffected.");
  });

  test("uses calm loading and error captions without native detail", () => {
    expect(breakLoadingCaption()).toContain("Reading");
    expect(breakErrorCaption(null)).toContain("unaffected");
    expect(breakStaleCaption(null)).toContain("last known summary shown");
    expect(breakErrorCaption("/private/path: permission denied")).not.toContain(
      "permission denied"
    );
    expect(breakStaleCaption("/private/path: permission denied")).not.toContain(
      "permission denied"
    );
  });
});
