import { describe, expect, test } from "bun:test";
import { compile, type AST } from "svelte/compiler";
import {
  consumerReminderPresentation,
  consumerWarning,
  developerTimerHeading,
  describeRhythm,
  focusProgress,
  formatMinuteDuration,
  formatSyncPreview,
  preBreakCueAvailable,
  startSyncPreviewClock,
  syncPreviewWorkMinutes,
  type ConsumerWarningInput
} from "./consumer-dashboard";
import type { GridPreview } from "./break-grid";
import type { DiagnosticsReport } from "./diagnostics";
import type { ReminderPhase, ReminderStatus } from "./reminder-status";
import type { ReminderSettings } from "./reminder-settings";

function status(
  phase: ReminderPhase,
  overrides: Partial<ReminderStatus> = {}
): ReminderStatus {
  return {
    phase,
    status: phase,
    remainingMilliseconds: phase === "working" ? 20 * 60_000 : null,
    pauseExpiresInMilliseconds: phase === "paused" ? 30 * 60_000 : null,
    overlayActive: false,
    settingsRevision: 1,
    stateRevision: 1,
    actionError: null,
    pauseAction: phase === "paused" ? "resume" : "pause",
    pauseActionLabel: phase === "paused" ? "Resume reminders" : "Pause for 30 minutes",
    pauseActionEnabled: phase === "working" || phase === "paused",
    takeBreakEnabled: phase === "working",
    previewEnabled: true,
    ...overrides
  };
}

const report: DiagnosticsReport = {
  operatingSystem: "linux",
  sessionType: "x11",
  desktop: "GNOME",
  display: ":0",
  monitors: [],
  monitorError: null,
  idleSeconds: 1,
  idleError: null,
  idleStatus: "available",
  activeWindowFullscreen: false,
  fullscreenError: null,
  fullscreenStatus: "available",
  storage: {
    activityHistory: { status: "available", recovery: "none", category: null, error: null },
    breakLedger: { status: "available", recovery: "none", category: null, error: null },
    reminderSettings: { status: "available", recovery: "none", category: null, error: null }
  },
  tray: { available: true, error: null }
};

describe("pre-break cue availability", () => {
  test("exposes the cue on Quartz macOS and qualified Linux X11 only", () => {
    expect(
      preBreakCueAvailable({
        ...report,
        operatingSystem: "macos",
        sessionType: null,
        probeBackend: { kind: "quartz" }
      })
    ).toBe(true);
    expect(preBreakCueAvailable({ ...report, probeBackend: { kind: "x11" } })).toBe(true);
    expect(
      preBreakCueAvailable({ ...report, sessionType: "wayland", probeBackend: { kind: "unsupported" } })
    ).toBe(false);
    expect(
      preBreakCueAvailable({
        ...report,
        operatingSystem: "windows",
        sessionType: null,
        probeBackend: { kind: "win32" }
      })
    ).toBe(false);
    expect(preBreakCueAvailable(null)).toBe(false);
  });
});

function warningInput(overrides: Partial<ConsumerWarningInput> = {}): ConsumerWarningInput {
  return {
    report,
    diagnosticsError: null,
    reminderStatus: status("working"),
    reminderStatusError: null,
    reminderActionError: null,
    settingsStorageHealth: { status: "available", recovery: "none" },
    settingsError: null,
    settingsErrorContext: null,
    overlayError: null,
    ...overrides
  };
}

describe("consumer reminder presentation", () => {
  test.each([
    ["working", "You’re in focus time.", true, true, false],
    ["paused", "Reminders are paused.", false, false, true],
    ["break", "Your eye break is in progress.", false, false, false],
    ["stopped", "Your workday is complete.", false, false, false]
  ] as const)("presents %s without invalid actions", (phase, heading, take, pause, resume) => {
    const result = consumerReminderPresentation(status(phase), null);
    expect(result.heading).toBe(heading);
    expect(result.showTakeBreak).toBe(take);
    expect(result.showPause).toBe(pause);
    expect(result.showResume).toBe(resume);
  });

  test.each([
    [
      "confirmed unavailable settings",
      { status: "unavailable", recovery: "retry" },
      "Automatic reminders have not started.",
      "Recover your saved timing"
    ],
    [
      "available settings during scheduler reconciliation",
      { status: "available", recovery: "none" },
      "Starting reminders…",
      "applying the saved timing"
    ],
    ["unknown settings IPC health", null, "Starting reminders…", "applying the saved timing"]
  ] as const)(
    "presents unavailable scheduler with %s",
    (_label, health, heading, secondary) => {
      const result = consumerReminderPresentation(status("unavailable"), null, health);
      expect(result.heading).toBe(heading);
      expect(result.secondary).toContain(secondary);
      expect(result.showTakeBreak || result.showPause || result.showResume).toBe(false);
    }
  );

  test("gives a preview precedence outside a scheduled break", () => {
    expect(
      consumerReminderPresentation(status("working", { overlayActive: true }), null).kind
    ).toBe("preview");
    expect(
      consumerReminderPresentation(status("paused", { overlayActive: true }), null).kind
    ).toBe("preview");
    expect(
      consumerReminderPresentation(status("break", { overlayActive: true }), null).kind
    ).toBe("break");
  });

  test("treats a failed status read as unavailable even with stale state", () => {
    const result = consumerReminderPresentation(status("working"), "IPC failed");
    expect(result.kind).toBe("unavailable");
    expect(result.secondary).toContain("retry automatically");
  });

  test("does not invent missing work or pause timing", () => {
    expect(
      consumerReminderPresentation(status("working", { remainingMilliseconds: null }), null)
        .secondary
    ).toBe("The next break time is unavailable.");
    expect(
      consumerReminderPresentation(
        status("paused", { pauseExpiresInMilliseconds: null }),
        null
      ).secondary
    ).toBe("The automatic resume time is unavailable.");
  });

  test("rounds exact, partial, and sub-minute durations with the native ceiling rule", () => {
    expect(formatMinuteDuration(60_000)).toBe("1 min");
    expect(formatMinuteDuration(120_000)).toBe("2 min");
    expect(formatMinuteDuration(60_001)).toBe("2 min");
    expect(formatMinuteDuration(59_999)).toBe("less than 1 min");
  });

  test("uses a quiet loading state before the first native response", () => {
    const result = consumerReminderPresentation(null, null);
    expect(result.kind).toBe("loading");
    expect(result.showTakeBreak || result.showPause || result.showResume).toBe(false);
  });
});

describe("developer reminder heading", () => {
  test("is truthful for unavailable, paused, stopped, and running states", () => {
    const available = { status: "available", recovery: "none" } as const;
    const unavailable = { status: "unavailable", recovery: "retry" } as const;
    expect(developerTimerHeading(status("working"), null, available)).toBe(
      "Your timer is running."
    );
    expect(developerTimerHeading(status("paused"), null, available)).toBe(
      "Your reminders are paused."
    );
    expect(developerTimerHeading(status("stopped"), null, available)).toBe(
      "Your workday is complete."
    );
    expect(developerTimerHeading(status("working"), null, unavailable)).toBe(
      "Automatic reminders have not started."
    );
    expect(developerTimerHeading(status("unavailable"), null, available)).toBe(
      "Starting reminders…"
    );
    expect(developerTimerHeading(status("working"), "IPC failed", unavailable)).toBe(
      "Reminder status is unavailable."
    );
  });
});

describe("consumer warnings", () => {
  test("is absent when the dashboard is healthy", () => {
    expect(consumerWarning(warningInput())).toBeNull();
  });

  test("gives tray failure priority and never exposes raw native errors", () => {
    const raw = "indicator construction failed at /secret/path";
    const warning = consumerWarning(
      warningInput({
        report: { ...report, tray: { available: false, error: raw } },
        diagnosticsError: "transport secret",
        reminderActionError: "action secret"
      })
    );
    expect(warning?.kind).toBe("tray");
    expect(warning?.message).toContain("Closing this window exits Unfocus");
    expect(JSON.stringify(warning)).not.toContain(raw);
    expect(JSON.stringify(warning)).not.toContain("secret");
  });

  test.each(["monitorError", "idleError", "fullscreenError"] as const)(
    "explains a %s failure while preserving timer continuity",
    (field) => {
      const warning = consumerWarning(
        warningInput({ report: { ...report, [field]: "raw probe error" } })
      );
      expect(warning?.kind).toBe("probes");
      expect(warning?.message).toContain("timer keeps running");
      expect(JSON.stringify(warning)).not.toContain("raw probe error");
    }
  );

  test.each([
    ["scheduler startup", status("unavailable"), null],
    ["missing scheduler status", null, null],
    ["a paused scheduler", status("paused"), null]
  ] as const)("uses timing-unaffected probe copy during %s", (_label, reminderStatus, reminderStatusError) => {
    const warning = consumerWarning(
      warningInput({
        report: { ...report, idleError: "raw probe error" },
        reminderStatus,
        reminderStatusError
      })
    );

    expect(warning?.kind).toBe("probes");
    expect(warning?.message).toBe("Reminder timing is unaffected by these checks.");
    expect(warning?.message).not.toContain("keeps running");
  });

  test("uses one warning for multiple probe failures", () => {
    const warning = consumerWarning(
      warningInput({
        report: { ...report, monitorError: "one", idleError: "two", fullscreenError: "three" }
      })
    );
    expect(warning?.kind).toBe("probes");
  });

  test("only claims the timer is running after an independent reminder read", () => {
    expect(
      consumerWarning(warningInput({ diagnosticsError: "IPC failed" }))?.message
    ).toContain("timer is still running");
    expect(
      consumerWarning(
        warningInput({ diagnosticsError: "IPC failed", reminderStatus: null })
      )?.message
    ).not.toContain("timer is still running");
    expect(
      consumerWarning(
        warningInput({ diagnosticsError: "IPC failed", reminderStatus: status("stopped") })
      )?.message
    ).not.toContain("timer is still running");
  });

  test("prioritizes direct reminder and settings failures ahead of background health", () => {
    expect(
      consumerWarning(
        warningInput({ reminderActionError: "raw", diagnosticsError: "diagnostics raw" })
      )?.kind
    ).toBe("reminder-action");
    const settingsWarning = consumerWarning(
      warningInput({
        settingsError: "raw",
        settingsErrorContext: "save",
        diagnosticsError: "diagnostics raw"
      })
    );
    expect(settingsWarning?.kind).toBe("settings");
    expect(settingsWarning?.message).toBe(
      "Try again after reviewing the current saved timing."
    );
  });

  test("reports unavailable reminder storage without claiming the timer runs", () => {
    const warning = consumerWarning(
      warningInput({
        settingsStorageHealth: { status: "unavailable", recovery: "retryOrStartNew" },
        report: {
          ...report,
          idleError: "raw probe failure",
          storage: {
            ...report.storage,
            reminderSettings: {
              status: "unavailable",
              recovery: "retryOrStartNew",
              category: "invalid",
              error: "/private/config/reminder-settings.json is malformed"
            }
          }
        }
      })
    );
    expect(warning?.kind).toBe("settings");
    expect(warning?.message).toContain("have not started");
    expect(JSON.stringify(warning)).not.toContain("/private");
    expect(JSON.stringify(warning)).not.toContain("keeps running");
  });

  test("does not treat stale invalid diagnostics as a failed native recovery", () => {
    const warning = consumerWarning(
      warningInput({
        report: {
          ...report,
          storage: {
            ...report.storage,
            reminderSettings: {
              status: "unavailable",
              recovery: "retryOrStartNew",
              category: "invalid",
              error: "stale invalid detail"
            }
          }
        },
        diagnosticsError: "follow-up diagnostics failed"
      })
    );

    expect(warning?.kind).toBe("diagnostics");
    expect(warning?.message).toContain("timer is still running");
    expect(warning?.message).not.toContain("have not started");
  });

  test("distinguishes settings load failure without exposing its raw error", () => {
    const warning = consumerWarning(
      warningInput({ settingsError: "private path", settingsErrorContext: "load" })
    );
    expect(warning?.heading).toBe("Saved timing could not be confirmed");
    expect(warning?.message).not.toMatch(/corrupt|stopped|have not started/i);
    expect(JSON.stringify(warning)).not.toContain("private path");
  });

  test.each([
    ["saveReloaded", "reloaded the current saved timing"],
    ["saveUnconfirmed", "could not confirm whether the requested timing was saved"]
  ] as const)("uses safe %s save copy without raw errors or retention claims", (context, copy) => {
    const warning = consumerWarning(
      warningInput({
        settingsError: "/private/config/reminder-settings.json: secret detail",
        settingsErrorContext: context
      })
    );

    expect(warning?.message).toContain(copy);
    expect(JSON.stringify(warning)).not.toContain("/private");
    expect(warning?.message).not.toMatch(/previous rhythm was retained/i);
  });

  test("an unavailable save follow-up does not claim the previous rhythm was retained", () => {
    const warning = consumerWarning(
      warningInput({
        settingsStorageHealth: { status: "unavailable", recovery: "retry" },
        settingsError: "raw save and follow-up failures",
        settingsErrorContext: "saveUnconfirmed"
      })
    );

    expect(warning?.heading).toBe("Timing save could not be confirmed");
    expect(warning?.message).toContain("could not confirm whether the requested timing was saved");
    expect(warning?.message).not.toMatch(/previous rhythm was retained/i);
    expect(JSON.stringify(warning)).not.toContain("raw save");
  });

  test("recovers once the current errors clear", () => {
    const degraded = warningInput({ reminderActionError: "raw failure" });
    expect(consumerWarning(degraded)).not.toBeNull();
    expect(consumerWarning({ ...degraded, reminderActionError: null })).toBeNull();
  });
});

const settings: ReminderSettings = {
  workMinutes: 20,
  breakSeconds: 20,
  syncAcrossDevices: false,
  gridOffsetMinutes: 0,
  preBreakCueEnabled: true
};

describe("focusProgress", () => {
  test("returns null without a status", () => {
    expect(focusProgress(null, settings)).toBeNull();
  });

  test("returns null without settings", () => {
    expect(focusProgress(status("working"), null)).toBeNull();
  });

  test("returns null when the remaining time is unavailable", () => {
    expect(
      focusProgress(status("working", { remainingMilliseconds: null }), settings)
    ).toBeNull();
  });

  test("returns null outside the working phase", () => {
    for (const phase of ["paused", "break", "stopped", "unavailable"] as const) {
      expect(focusProgress(status(phase), settings)).toBeNull();
    }
  });

  test("returns null while a preview overlay is open", () => {
    expect(
      focusProgress(status("working", { overlayActive: true }), settings)
    ).toBeNull();
  });

  test("reports the elapsed fraction of the work interval", () => {
    expect(
      focusProgress(status("working", { remainingMilliseconds: 10 * 60_000 }), settings)
    ).toBe(0.5);
  });

  test("clamps to zero when remaining exceeds the interval", () => {
    expect(
      focusProgress(status("working", { remainingMilliseconds: 40 * 60_000 }), settings)
    ).toBe(0);
  });

  test("clamps to one when remaining is negative", () => {
    expect(
      focusProgress(status("working", { remainingMilliseconds: -5_000 }), settings)
    ).toBe(1);
  });

  test("returns null for a non-positive work interval", () => {
    expect(
      focusProgress(status("working"), {
        workMinutes: 0,
        breakSeconds: 20,
        syncAcrossDevices: false,
        gridOffsetMinutes: 0,
        preBreakCueEnabled: true
      })
    ).toBeNull();
  });
});

describe("describeRhythm", () => {
  test("describes the rhythm with its sync state", () => {
    expect(
      describeRhythm({
        workMinutes: 20,
        breakSeconds: 20,
        syncAcrossDevices: false,
        gridOffsetMinutes: 0,
        preBreakCueEnabled: true
      })
    ).toBe("20 min focus → 20 sec rest");

    expect(
      describeRhythm({
        workMinutes: 20,
        breakSeconds: 20,
        syncAcrossDevices: true,
        gridOffsetMinutes: 330,
        preBreakCueEnabled: true
      })
    ).toBe("20 min focus → 20 sec rest · synced across devices");
  });
});

describe("syncPreviewWorkMinutes", () => {
  // The preview must describe the setting the user is about to save, not a
  // stale mix of the last-saved work minutes and the still-typed offset.
  test("prefers the draft value once it validates", () => {
    expect(syncPreviewWorkMinutes(25, 20)).toBe(25);
  });

  test("falls back to the saved value while the draft does not validate", () => {
    expect(syncPreviewWorkMinutes(undefined, 20)).toBe(20);
  });
});

describe("startSyncPreviewClock", () => {
  test("publishes the current time before waiting for the first refresh", () => {
    const updates: number[] = [];
    const times = [1_000, 3_000];
    let scheduledRefresh = () => {};
    let scheduledIntervalMs = 0;
    let cleanedUp = false;

    const cleanup = startSyncPreviewClock(
      (nowMs) => updates.push(nowMs),
      () => times.shift() ?? 0,
      (refresh, intervalMs) => {
        scheduledRefresh = refresh;
        scheduledIntervalMs = intervalMs;
        return () => {
          cleanedUp = true;
        };
      }
    );

    expect(updates).toEqual([1_000]);
    expect(scheduledIntervalMs).toBe(2_000);
    scheduledRefresh();
    expect(updates).toEqual([1_000, 3_000]);
    cleanup();
    expect(cleanedUp).toBe(true);
  });
});

describe("formatSyncPreview", () => {
  const timeFormat = new Intl.DateTimeFormat([], { hour: "numeric", minute: "2-digit" });

  test("pads minutes past the hour with a leading zero", () => {
    const preview: GridPreview = { kind: "hourly", minutes: [0, 20, 40] };
    expect(formatSyncPreview(preview, 330, timeFormat)).toBe(
      "Breaks at :00, :20, :40 past the hour, UTC+05:30."
    );
  });

  test("formats upcoming absolute times with the offset", () => {
    const preview: GridPreview = { kind: "upcoming", atMs: [0] };
    const listed = timeFormat.format(new Date(0));
    expect(formatSyncPreview(preview, 0, timeFormat)).toBe(
      `Next breaks at ${listed}, UTC.`
    );
  });

  test("describes a 1-minute interval without listing all sixty minutes", () => {
    const preview: GridPreview = { kind: "everyMinute" };
    expect(formatSyncPreview(preview, 330, timeFormat)).toBe(
      "Breaks every minute, UTC+05:30."
    );
  });
});

function staticAttribute(element: AST.RegularElement, name: string): string | null {
  const attribute = element.attributes.find(
    (candidate): candidate is AST.Attribute =>
      candidate.type === "Attribute" && candidate.name === name
  );
  if (!attribute || attribute.value === true || !Array.isArray(attribute.value)) return null;
  if (attribute.value.length !== 1 || attribute.value[0].type !== "Text") return null;
  return attribute.value[0].data;
}

describe("ConsumerDashboard decluttered layout", () => {
  test("nests Start at login inside #timing-editor outside <form>, surfaces inline startup errors, and folds stretches into activity-stats", async () => {
    const source = await Bun.file(new URL("./ConsumerDashboard.svelte", import.meta.url)).text();
    const compiled = compile(source, {
      filename: "src/lib/ConsumerDashboard.svelte",
      generate: false,
      modernAst: true
    });
    expect(compiled.warnings).toEqual([]);

    // Verify Start at login checkbox is inside #timing-editor but NOT inside <form>,
    // .startup-inline-error exists outside #timing-editor for !timingEditorExpanded && startup.error,
    // and standalone .stretch-note prose is removed in favor of a 4th .activity-stats cell.
    expect(source).not.toContain("stretch-note");
    expect(source).toContain("startup-inline-error");
    expect(source).toContain("formatActivityPeriodLine");
    expect(source).toContain("Stretches ≥{formatActivityDuration(todayActivity.deepBlockMinSeconds)}");

    const editorStart = source.indexOf('id="timing-editor"');
    const formEnd = source.indexOf("</form>", editorStart);
    const advancedStart = source.indexOf('<details class="advanced">', formEnd);
    const startupTogglePos = source.indexOf('id="startup-setting-description"');
    expect(editorStart).toBeGreaterThan(-1);
    expect(startupTogglePos).toBeGreaterThan(formEnd);
    expect(startupTogglePos).toBeLessThan(advancedStart);

    let startupDescriptionAncestors: string[] | null = null;
    let inlineStartupErrorAncestors: string[] | null = null;
    let activityStatCellCount = 0;
    let periodContextParagraphCount = 0;

    function visit(value: unknown, ancestors: string[]) {
      if (Array.isArray(value)) {
        for (const item of value) visit(item, ancestors);
        return;
      }
      if (value === null || typeof value !== "object") return;

      let nextAncestors = ancestors;
      if ((value as { type?: string }).type === "RegularElement") {
        const element = value as AST.RegularElement;
        const id = staticAttribute(element, "id");
        const classes = new Set((staticAttribute(element, "class") ?? "").split(/\s+/).filter(Boolean));
        const tagKey = `${element.name}${id ? `#${id}` : ""}${classes.size ? `.${[...classes].join(".")}` : ""}`;

        if (id === "startup-setting-description") {
          startupDescriptionAncestors = ancestors;
        }
        if (classes.has("startup-inline-error")) {
          inlineStartupErrorAncestors = ancestors;
        }
        if (classes.has("activity-stats")) {
          activityStatCellCount = element.fragment.nodes.filter(
            (node): node is AST.RegularElement =>
              node.type === "RegularElement" &&
              (staticAttribute(node, "class") ?? "").split(/\s+/).includes("stat")
          ).length;
        }
        if (classes.has("period-context")) {
          periodContextParagraphCount = element.fragment.nodes.filter(
            (node): node is AST.RegularElement =>
              node.type === "RegularElement" && node.name === "p"
          ).length;
        }

        nextAncestors = [...ancestors, tagKey];
      }

      for (const child of Object.values(value as Record<string, unknown>)) {
        visit(child, nextAncestors);
      }
    }

    visit(compiled.ast.fragment, []);

    expect(startupDescriptionAncestors).not.toBeNull();
    expect(startupDescriptionAncestors!.some((key) => key.startsWith("div#timing-editor"))).toBe(true);
    expect(startupDescriptionAncestors!.some((key) => key.startsWith("form"))).toBe(false);

    expect(inlineStartupErrorAncestors).not.toBeNull();
    expect(inlineStartupErrorAncestors!.some((key) => key.startsWith("section.rhythm"))).toBe(true);
    expect(inlineStartupErrorAncestors!.some((key) => key.startsWith("div#timing-editor"))).toBe(false);

    expect(activityStatCellCount).toBe(4);
    expect(periodContextParagraphCount).toBe(1);
  });
});
