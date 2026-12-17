import { describe, expect, test } from "bun:test";
import {
  applyOptimisticFocusPreferencePatch,
  createOptimisticFocusPreferencesState,
  describeSwitchRhythm,
  focusBlockSegments,
  focusEditorialCopy,
  focusSwitchCaption,
  focusSwitchRefreshCaption,
  focusSwitchRhythmOpacity,
  focusSwitchStemHeight,
  formatAverageSwitchCadence,
  formatBreakReturnLine,
  formatFocusSwitchCount,
  formatFocusSwitchRate,
  readWindowBreakReturnAnchor,
  readWindowDriftWhisper,
  resolveEffectiveFocusSummary,
  resolveImpulseDraftAfterSubmit,
  settleOptimisticFocusPreferenceSave,
  syncInputDraft,
  weekFocusSwitchCaption,
  type BreakReturnAnchor,
  type DriftWhisperPayload,
  type FocusBlockSegment,
  type FocusLiveState,
  type FocusPreferencesInput,
  type FocusSwitchSummary,
  type ParkedImpulse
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
    focusState: "idle",
    currentApp: null,
    recentApps: [],
    driftApps: [],
    inProgressSeconds: 0,
    blockTargetSeconds: 1_200,
    todayBlocks: 0,
    dailyGoalBlocks: 4,
    streakDays: 0,
    restCrescents: 1,
    driftWhisperEnabled: true,
    whisperSnoozedUntilMs: null,
    anchorTask: "",
    anchorApps: [],
    parkedImpulses: [],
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

  test("produces calm, emoji-free editorial copy across steady, drifting, held, idle, and goal-met states", () => {
    const steadyPinned = focusEditorialCopy(
      summary({
        focusState: "steady",
        currentApp: "VS Code",
        anchorApps: ["VS Code"],
        inProgressSeconds: 14 * 60,
        blockTargetSeconds: 20 * 60,
        todayBlocks: 2,
        dailyGoalBlocks: 4
      })
    );
    expect(steadyPinned.headline).toBe("Steady in VS Code");
    expect(steadyPinned.accentPart).toBeNull();
    expect(steadyPinned.subtitle).toContain("6");
    expect(steadyPinned.subtitle).toContain("VS Code");

    const steadyUnpinned = focusEditorialCopy(
      summary({
        focusState: "steady",
        currentApp: null,
        anchorApps: [],
        inProgressSeconds: 5 * 60,
        blockTargetSeconds: 20 * 60,
        todayBlocks: 0,
        dailyGoalBlocks: 4
      })
    );
    expect(steadyUnpinned.headline).toBe("Steady focus");
    expect(steadyUnpinned.accentPart).toBeNull();
    expect(steadyUnpinned.subtitle).toContain("15");

    const driftingSingle = focusEditorialCopy(
      summary({
        focusState: "drifting",
        driftApps: ["Slack"],
        anchorApps: ["VS Code"],
        inProgressSeconds: 14 * 60,
        blockTargetSeconds: 20 * 60,
        todayBlocks: 2,
        dailyGoalBlocks: 4
      })
    );
    expect(driftingSingle.headline).toBe("Holding at 14m —");
    expect(driftingSingle.accentPart).toBe("wandered to Slack");
    expect(driftingSingle.subtitle).toContain("Your progress is safe");
    expect(driftingSingle.subtitle).toContain("VS Code");

    const driftingPair = focusEditorialCopy(
      summary({
        focusState: "drifting",
        driftApps: ["Slack", "Safari"],
        inProgressSeconds: 14 * 60,
        blockTargetSeconds: 20 * 60,
        todayBlocks: 2,
        dailyGoalBlocks: 4
      })
    );
    expect(driftingPair.accentPart).toBe("wandered to Slack & Safari");

    const driftingUnattributed = focusEditorialCopy(
      summary({
        focusState: "drifting",
        driftApps: [],
        inProgressSeconds: 14 * 60,
        blockTargetSeconds: 20 * 60,
        todayBlocks: 2,
        dailyGoalBlocks: 4
      })
    );
    expect(driftingUnattributed.accentPart).toBe("rapid window switching");

    const held = focusEditorialCopy(
      summary({
        focusState: "held",
        inProgressSeconds: 14 * 60,
        blockTargetSeconds: 20 * 60,
        todayBlocks: 2,
        dailyGoalBlocks: 4
      })
    );
    expect(held.headline).toBe("Holding at 14m");
    expect(held.accentPart).toBeNull();
    expect(held.subtitle).toContain("safe");

    const idle = focusEditorialCopy(
      summary({
        focusState: "idle",
        anchorApps: ["VS Code"]
      })
    );
    expect(idle.headline).toBe("Ready when you start");
    expect(idle.accentPart).toBeNull();

    const goalMet = focusEditorialCopy(
      summary({
        focusState: "idle",
        todayBlocks: 4,
        dailyGoalBlocks: 4
      })
    );
    expect(goalMet.headline).toBe("Daily focus goal complete");
    expect(goalMet.accentPart).toBeNull();

    for (const copy of [steadyPinned, steadyUnpinned, driftingSingle, held, idle, goalMet]) {
      const combined = `${copy.headline} ${copy.accentPart ?? ""} ${copy.subtitle}`;
      expect(combined).not.toMatch(/[🛡⏸●◆]/u);
    }
  });

  test("builds exact done, steady/holding, and empty horizon segments for 1..=8 goal blocks", () => {
    expect(
      focusBlockSegments({
        todayBlocks: 2,
        dailyGoalBlocks: 4,
        inProgressSeconds: 600,
        blockTargetSeconds: 1_200,
        focusState: "steady"
      })
    ).toEqual([
      { state: "done", fillPercent: 100 },
      { state: "done", fillPercent: 100 },
      { state: "steady", fillPercent: 50 },
      { state: "empty", fillPercent: 0 }
    ]);

    expect(
      focusBlockSegments({
        todayBlocks: 1,
        dailyGoalBlocks: 3,
        inProgressSeconds: 1_500,
        blockTargetSeconds: 1_200,
        focusState: "drifting"
      })
    ).toEqual([
      { state: "done", fillPercent: 100 },
      { state: "holding", fillPercent: 100 },
      { state: "empty", fillPercent: 0 }
    ]);

    expect(
      focusBlockSegments({
        todayBlocks: 0,
        dailyGoalBlocks: 1,
        inProgressSeconds: -10,
        blockTargetSeconds: 1_200,
        focusState: "held"
      })
    ).toEqual([{ state: "holding", fillPercent: 0 }]);

    expect(
      focusBlockSegments({
        todayBlocks: 0,
        dailyGoalBlocks: 8,
        inProgressSeconds: 0,
        blockTargetSeconds: 1_200,
        focusState: "idle"
      })
    ).toHaveLength(8);

    expect(
      focusBlockSegments({
        todayBlocks: 5,
        dailyGoalBlocks: 4,
        inProgressSeconds: 300,
        blockTargetSeconds: 1_200,
        focusState: "steady"
      })
    ).toEqual([
      { state: "done", fillPercent: 100 },
      { state: "done", fillPercent: 100 },
      { state: "done", fillPercent: 100 },
      { state: "done", fillPercent: 100 }
    ]);
  });

  test("protects active input drafts from background poll clobbering", () => {
    expect(syncInputDraft("Ship auth tok", "Old task", true)).toBe("Ship auth tok");
    expect(syncInputDraft("", "Old task", true)).toBe("");
    expect(syncInputDraft("Old", "Updated", false)).toBe("Updated");
  });

  test("formats break-return anchor lines cleanly and returns null when empty", () => {
    expect(formatBreakReturnLine(null)).toBeNull();
    expect(formatBreakReturnLine({ label: null, parkedCount: 0 })).toBeNull();
    expect(formatBreakReturnLine({ label: "   ", parkedCount: 0 })).toBeNull();
    expect(
      formatBreakReturnLine({ label: "Ship auth token refresh · VS Code", parkedCount: 0 })
    ).toBe("Returning to · Ship auth token refresh · VS Code");
    expect(formatBreakReturnLine({ label: null, parkedCount: 1 })).toBe(
      "1 parked thought waiting in Unfocus"
    );
    expect(formatBreakReturnLine({ label: "VS Code", parkedCount: 2 })).toBe(
      "Returning to · VS Code · 2 parked thoughts waiting in Unfocus"
    );
  });

  test("reads native window break-return anchor and drift whisper globals safely", () => {
    expect(readWindowBreakReturnAnchor(undefined)).toBeNull();
    expect(readWindowBreakReturnAnchor({})).toBeNull();
    expect(readWindowBreakReturnAnchor({ __UNFOCUS_RETURN_ANCHOR__: { label: null, parkedCount: 0 } })).toBeNull();
    expect(
      readWindowBreakReturnAnchor({
        __UNFOCUS_RETURN_ANCHOR__: { label: "Ship auth · VS Code", parkedCount: 2 }
      })
    ).toEqual({ label: "Ship auth · VS Code", parkedCount: 2 });

    expect(readWindowDriftWhisper(undefined)).toBeNull();
    expect(readWindowDriftWhisper({ __UNFOCUS_DRIFT_WHISPER__: { targetLabel: "", minutesLeft: 6 } })).toBeNull();
    expect(
      readWindowDriftWhisper({
        __UNFOCUS_DRIFT_WHISPER__: { targetLabel: "VS Code", minutesLeft: 6 }
      })
    ).toEqual({ targetLabel: "VS Code", minutesLeft: 6 });

    // Type-check exports used by Task 5 and overlay/cue views
    const state: FocusLiveState = "steady";
    const seg: FocusBlockSegment = "holding";
    const impulse: ParkedImpulse = { id: 1, text: "Check logs", createdAtMs: 100 };
    const prefs: FocusPreferencesInput = {
      dailyGoalBlocks: 4,
      driftWhisperEnabled: true,
      anchorTask: "Write tests",
      anchorApps: ["VS Code"],
      tzOffsetMinutes: 0,
      dayStartHour: 4
    };
    const anchor: BreakReturnAnchor = { label: "VS Code", parkedCount: 1 };
    const whisper: DriftWhisperPayload = { targetLabel: "VS Code", minutesLeft: 6 };
    expect([state, seg, impulse.id, prefs.dailyGoalBlocks, anchor.parkedCount, whisper.minutesLeft]).toHaveLength(6);
  });

  test("layers concurrent preference edits optimistically until the latest save settles", () => {
    const base = summary({
      anchorTask: "",
      anchorApps: [],
      dailyGoalBlocks: 4,
      driftWhisperEnabled: true
    });
    const context = { tzOffsetMinutes: 330, dayStartHour: 4 };

    let opt = createOptimisticFocusPreferencesState();
    // 1. User blurs "One thing" -> commits anchorTask while IPC is in flight
    const first = applyOptimisticFocusPreferencePatch(
      opt,
      base,
      { anchorTask: "Ship auth" },
      context
    );
    opt = first.nextState;
    expect(first.preferences).toEqual({
      anchorTask: "Ship auth",
      anchorApps: [],
      dailyGoalBlocks: 4,
      driftWhisperEnabled: true,
      tzOffsetMinutes: 330,
      dayStartHour: 4
    });

    // 2. Before IPC #1 resolves, user pins VS Code -> must keep anchorTask: "Ship auth"
    const effectiveAfterTask = resolveEffectiveFocusSummary(base, opt);
    expect(effectiveAfterTask.anchorTask).toBe("Ship auth");
    const second = applyOptimisticFocusPreferencePatch(
      opt,
      base,
      { anchorApps: [...effectiveAfterTask.anchorApps, "VS Code"] },
      context
    );
    opt = second.nextState;
    expect(second.preferences.anchorTask).toBe("Ship auth");
    expect(second.preferences.anchorApps).toEqual(["VS Code"]);

    // 3. Before IPC #1/#2 resolve, user rapidly clicks goal + twice (4 -> 5 -> 6) and disables whisper
    const step1 = applyOptimisticFocusPreferencePatch(
      opt,
      base,
      { dailyGoalBlocks: resolveEffectiveFocusSummary(base, opt).dailyGoalBlocks + 1 },
      context
    );
    opt = step1.nextState;
    expect(step1.preferences.dailyGoalBlocks).toBe(5);

    const step2 = applyOptimisticFocusPreferencePatch(
      opt,
      base,
      { dailyGoalBlocks: resolveEffectiveFocusSummary(base, opt).dailyGoalBlocks + 1 },
      context
    );
    opt = step2.nextState;
    expect(step2.preferences.dailyGoalBlocks).toBe(6);

    const whisperOff = applyOptimisticFocusPreferencePatch(
      opt,
      base,
      { driftWhisperEnabled: false },
      context
    );
    opt = whisperOff.nextState;
    expect(whisperOff.preferences).toEqual({
      anchorTask: "Ship auth",
      anchorApps: ["VS Code"],
      dailyGoalBlocks: 6,
      driftWhisperEnabled: false,
      tzOffsetMinutes: 330,
      dayStartHour: 4
    });
    expect(opt.inFlightCount).toBe(5);

    // Settling earlier saves keeps optimistic overrides until the final save settles
    for (let i = 0; i < 4; i += 1) {
      opt = settleOptimisticFocusPreferenceSave(opt);
      const stillEffective = resolveEffectiveFocusSummary(base, opt);
      expect(stillEffective.anchorTask).toBe("Ship auth");
      expect(stillEffective.anchorApps).toEqual(["VS Code"]);
      expect(stillEffective.dailyGoalBlocks).toBe(6);
      expect(stillEffective.driftWhisperEnabled).toBe(false);
    }

    // Final save settles -> optimistic state clears back to canonical summary
    opt = settleOptimisticFocusPreferenceSave(opt);
    expect(opt.inFlightCount).toBe(0);
    expect(resolveEffectiveFocusSummary(base, opt)).toBe(base);
  });

  test("restores failed impulse draft only when the input has not been reused", () => {
    expect(resolveImpulseDraftAfterSubmit("", "Call dentist", true)).toBe("");
    expect(resolveImpulseDraftAfterSubmit("", "Call dentist", undefined)).toBe("");
    expect(resolveImpulseDraftAfterSubmit("", "Call dentist", false)).toBe("Call dentist");
    expect(resolveImpulseDraftAfterSubmit("Next thought", "Call dentist", false)).toBe("Next thought");
  });
});
