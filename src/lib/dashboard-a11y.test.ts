// src/lib/dashboard-a11y.test.ts
import { describe, expect, test } from "bun:test";
import { render } from "svelte/server";
import type { ComponentProps } from "svelte";
import type { BreakSummary } from "./break-summary";
import type { TodayActivity } from "./today-activity";
import { consumerReminderPresentation } from "./consumer-dashboard";
import { refreshFailed, refreshLoading, refreshSucceeded } from "./refresh-state";
import type { ReminderStatus } from "./reminder-status";
import { initialStartAtLoginState } from "./start-at-login";
import { matchingText } from "./test-render";

const { default: ConsumerDashboard } = await import("./ConsumerDashboard.svelte");

function status(partial: Partial<ReminderStatus>): ReminderStatus {
  return {
    phase: "working",
    status: "Next break in 20 min",
    remainingMilliseconds: 20 * 60_000,
    pauseExpiresInMilliseconds: null,
    overlayActive: false,
    settingsRevision: 0,
    stateRevision: 0,
    actionError: null,
    pauseAction: "pause",
    pauseActionLabel: "Pause for 30 minutes",
    pauseActionEnabled: true,
    takeBreakEnabled: true,
    previewEnabled: true,
    ...partial
  };
}

function dashboard(
  reminderStatus = status({}),
  overrides: Partial<ComponentProps<typeof ConsumerDashboard>> = {}
): string {
  const noop = () => {};
  return render(ConsumerDashboard, {
    props: {
      startup: initialStartAtLoginState(),
      presentation: consumerReminderPresentation(reminderStatus, null),
      reminderStatus, reminderStatusError: null, warning: null,
      reminderActionPending: null, reminderActionResult: null,
      overlayRunning: false, diagnosticsReady: true,
      activityRefresh: refreshLoading<TodayActivity>(), activityStorageHealth: null,
      activityRecoveryPending: null, activityRecoveryError: null,
      breakRefresh: refreshLoading<BreakSummary>(), breakStorageHealth: null,
      breakRecoveryPending: null, breakRecoveryError: null,
      dayStartHour: 0, savedSettings: null, settingsStorageHealth: null,
      settingsRecoveryPending: null, settingsOperationPending: null,
      settingsRecoveryError: false, timingEditorExpanded: false,
      workMinutesInput: "20", breakSecondsInput: "20",
      syncAcrossDevices: false, gridOffsetMinutes: 0,
      preBreakCueEnabled: true, preBreakCueAvailable: false,
      settingsLoading: false, settingsSaving: false,
      settingsValidation: { settings: null, workMinutesError: null, breakSecondsError: null },
      workMinutesError: null, breakSecondsError: null, settingsError: null,
      settingsErrorContext: null, settingsResult: null, authorWebsiteError: false,
      onStartupChange: noop, onStartupRetry: noop, onTakeBreak: noop,
      onPauseAction: noop, onPreview: noop, onToggleTimingEditor: noop,
      onWorkMinutesInput: noop, onBreakSecondsInput: noop, onToggleSync: noop,
      onTogglePreBreakCue: noop, onSaveSettings: noop, onResetSettings: noop,
      onRetrySettings: noop, onOpenDeveloperMode: noop, onDayStartChange: noop,
      onOpenAuthorWebsite: noop, onViewHistory: noop, onRetryActivity: noop,
      onStartNewActivity: noop, onRetryBreakHistory: noop, onStartNewBreakHistory: noop,
      ...overrides
    }
  }).body;
}

const buttons = 'section[aria-label="Reminder actions"] button[type="button"]';
const enabled = buttons + ':not([disabled]):not([tabindex="-1"]):not([aria-hidden="true"])';

describe("dashboard accessibility", () => {
  test("announces state, action feedback and saved settings in separate polite regions", () => {
    const html = dashboard(status({}), {
      reminderActionResult: "Reminders resumed.", settingsResult: "saved"
    });
    expect(matchingText(html, '[aria-live="polite"][aria-atomic="true"] h1'))
      .toEqual(["You’re in focus time."]);
    expect(matchingText(html, 'section[aria-label="Reminder actions"] [aria-live="polite"]'))
      .toEqual(["Reminders resumed."]);
    expect(matchingText(html, '[aria-live="polite"]')).toContain("Settings saved.");
  });

  test("renders the native actions for working, paused and break phases", () => {
    expect(matchingText(dashboard(), enabled)).toEqual(["Take a break", "Pause for 30 minutes"]);
    const paused = dashboard(status({
      phase: "paused", pauseAction: "resume", pauseActionLabel: "Resume reminders",
      takeBreakEnabled: false, pauseExpiresInMilliseconds: 60_000
    }));
    expect(matchingText(paused, enabled)).toEqual(["Resume reminders"]);
    expect(matchingText(dashboard(status({ phase: "break" })), buttons)).toEqual([]);
  });

  test("disables unavailable and pending actions", () => {
    expect(matchingText(dashboard(status({ takeBreakEnabled: false })), enabled))
      .toEqual(["Pause for 30 minutes"]);
    const pending = dashboard(status({}), { reminderActionPending: "pause_reminders" });
    expect(matchingText(pending, buttons + "[disabled]")).toEqual(["Take a break", "Pausing…"]);
  });
});

describe("activity strip capture time", () => {
  const activity: TodayActivity = {
    windowLabel: "Last 24 hours", windowSeconds: 86_400, activeSeconds: 3_600,
    afkSeconds: 1_800, unknownSeconds: 81_000, longestActiveSeconds: 3_600,
    deepBlockCount: 1, deepBlockMinSeconds: 1_500, afkThresholdSeconds: 300,
    currentKind: "active", probeStatus: "available",
    strip: Array.from({ length: 48 }, (_, index) => ({
      activeRatio: index >= 46 ? 1 : 0, afkRatio: index === 45 ? 1 : 0
    }))
  };
  const captured = new Date(2026, 0, 2, 12, 37).getTime();
  const fresh = refreshSucceeded(activity, captured);
  const stale = refreshFailed(fresh, "IPC failed");
  const date = new Intl.DateTimeFormat([], {
    month: "short", day: "numeric", hour: "numeric", minute: "2-digit"
  });
  const time = new Intl.DateTimeFormat([], { hour: "numeric", minute: "2-digit" });

  test.each([
    ["fresh", fresh, captured],
    ["stale", stale, captured],
    ["recovered", refreshSucceeded(activity, captured + 120_000), captured + 120_000]
  ] as const)(
    "aligns the visible range and keyboard-selected interval to the %s sample",
    (_, activityRefresh, end) => {
      const html = dashboard(status({}), { activityRefresh });
      const retained = activityRefresh.status === "stale";
      const range = date.format(end - 86_400_000) + " – " + date.format(end);
      const last = time.format(end - 1_800_000) + "–" + time.format(end);
      expect(matchingText(html, ".range-label")).toEqual([
        range.replace(/\s+/g, " ") + (retained ? " · Last known" : "")
      ]);
      expect(matchingText(html, ".strip[role=group]", "aria-label")).toEqual([
        retained ? "Last-known activity, half-hour intervals" : "Activity, half-hour intervals"
      ]);
      expect(matchingText(html, ".strip button")).toHaveLength(48);
      const labels = matchingText(html, '.strip button[tabindex="0"]', "aria-label");
      expect(labels).toHaveLength(1);
      expect(labels[0].startsWith(last.replace(/\s+/g, " ") + ":")).toBe(true);
      expect(matchingText(html, ".endpoint")).toEqual([retained ? "last known" : "now"]);
      expect(matchingText(html, ".stretch-note")).toEqual(["1 activity stretch of 25m or more."]);
    }
  );
});
