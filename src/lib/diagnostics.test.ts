// src/lib/diagnostics.test.ts
import { describe, expect, test } from "bun:test";
import { render } from "svelte/server";
import type { BreakSummary } from "./break-summary";
import type { ReminderSettingsView } from "./reminder-settings";
import type { TodayActivity } from "./today-activity";
import { initialDeveloperCuePreviewState } from "./developer-cue-preview";
import { initialReflectionResource } from "./reflection-resource";
import { refreshLoading } from "./refresh-state";
import { matchingText } from "./test-render";
import {
  diagnosticsHealth,
  diagnosticsHealthLabel,
  probeBackend,
  type DiagnosticsReport
} from "./diagnostics";

const report: DiagnosticsReport = {
  operatingSystem: "linux",
  sessionType: "x11",
  desktop: null,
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
  tray: {
    available: true,
    error: null
  }
};

const { default: DeveloperDashboard } = await import("./DeveloperDashboard.svelte");

function probeCaptions(report: DiagnosticsReport) {
  const noop = () => {};
  const { body } = render(DeveloperDashboard, {
    props: {
      report, activityResource: initialReflectionResource<TodayActivity>(),
      breakResource: initialReflectionResource<BreakSummary>(),
      diagnosticsError: null, diagnosticsCurrentSuccessful: true, overlayError: null,
      reminderStatus: null, reminderStatusError: null, reminderActionError: null,
      reminderActionPending: null, reminderActionResult: null, refreshing: false,
      overlayRunning: false, cuePreviewState: initialDeveloperCuePreviewState(), cuePreviewError: null,
      workMinutesInput: "20", breakSecondsInput: "20", savedSettings: null,
      settingsStorageHealth: null, settingsSnapshotRefresh: refreshLoading<ReminderSettingsView>(),
      settingsRecoveryPending: null, settingsOperationPending: null, settingsRecoveryError: false,
      settingsLoading: false, settingsSaving: false,
      settingsValidation: { settings: null, workMinutesError: null, breakSecondsError: null },
      workMinutesError: null, breakSecondsError: null, settingsError: null, settingsResult: null,
      onReturnToConsumerMode: noop, onRefresh: noop, onPauseAction: noop, onTakeBreak: noop,
      onPreview: noop, onCuePreview: noop, onCloseCuePreview: noop,
      onWorkMinutesInput: noop, onBreakSecondsInput: noop, onSaveSettings: noop,
      onResetSettings: noop, onRetrySettings: noop
    }
  });
  return matchingText(body, 'section[aria-label="Platform probe summary"] article small').slice(2, 4);
}

describe("diagnostics presentation", () => {
  test("attributes live readings to the reported backend and preserves probe failures", () => {
    expect(probeCaptions({ ...report, operatingSystem: "windows", probeBackend: { kind: "win32" } }))
      .toEqual(["Win32 last input", "Win32 foreground window"]);
    expect(probeCaptions({ ...report, sessionType: "wayland",
      probeBackend: { kind: "sway", version: "1.11", candidate: true } }))
      .toEqual(["Wayland idle notifier", "Sway window tree"]);
    expect(probeCaptions({ ...report, probeBackend: { kind: "quartz" } }))
      .toEqual(["Quartz event source", "Quartz window list"]);
    expect(probeCaptions(report)).toEqual(["XScreenSaver extension", "EWMH window state"]);
    expect(probeCaptions({ ...report, idleStatus: "pending", fullscreenStatus: "failed",
      fullscreenError: "No active window" }))
      .toEqual(["Waiting for the first probe reading", "No active window"]);
  });

  test("treats pending probe diagnostics as startup state rather than failure", () => {
    const pending: DiagnosticsReport = {
      ...report,
      idleSeconds: null,
      idleError: null,
      idleStatus: "pending",
      activeWindowFullscreen: null,
      fullscreenError: null,
      fullscreenStatus: "pending"
    };

    expect(diagnosticsHealth(pending, null)).toBe("healthy");
    expect(pending.idleError).toBeNull();
    expect(pending.fullscreenError).toBeNull();
  });

  test("does not present probe errors as healthy", () => {
    const degraded = { ...report, idleSeconds: null, idleError: "probe failed" };
    expect(diagnosticsHealth(degraded, null)).toBe("degraded");
    expect(diagnosticsHealthLabel("degraded")).toBe("Degraded");
  });

  test("degrades when monitor enumeration fails", () => {
    expect(diagnosticsHealth({ ...report, monitorError: "enumeration failed" }, null)).toBe(
      "degraded"
    );
  });

  test("degrades when the native tray is known to be unavailable", () => {
    expect(
      diagnosticsHealth(
        {
          ...report,
          tray: { available: false, error: "indicator construction failed" }
        },
        null
      )
    ).toBe("degraded");
  });

  test("degrades when the native tray is unavailable without a current error", () => {
    expect(
      diagnosticsHealth(
        {
          ...report,
          tray: { available: false, error: null }
        },
        null
      )
    ).toBe("degraded");
  });

  test("does not guess X11 for unsupported platforms", () => {
    expect(
      probeBackend({
        ...report,
        operatingSystem: "windows",
        sessionType: null,
        probeBackend: { kind: "unsupported" }
      }).name
    ).toBe("windows (unsupported)");
    expect(
      probeBackend({
        ...report,
        sessionType: "wayland",
        probeBackend: { kind: "unsupported" }
      }).name
    ).toBe("wayland (unsupported)");
  });

  test("labels the Sway candidate from the Rust backend field", () => {
    expect(
      probeBackend({
        ...report,
        sessionType: "wayland",
        desktop: "sway",
        probeBackend: { kind: "sway", version: "1.11", candidate: true }
      }).name
    ).toBe("Sway 1.11 (candidate)");
  });

  test("labels Win32 when the Rust backend reports it", () => {
    expect(
      probeBackend({
        ...report,
        operatingSystem: "windows",
        sessionType: "win32",
        probeBackend: { kind: "win32" }
      }).name
    ).toBe("Win32");
  });

  test("storage diagnostics retain technical category and degrade health", () => {
    const degraded: DiagnosticsReport = {
      ...report,
      storage: {
        ...report.storage,
        activityHistory: {
          status: "unavailable",
          recovery: "retryOrStartNew",
          category: "invalid",
          error: "activity-history.json contains unsupported version 9"
        }
      }
    };

    expect(diagnosticsHealth(degraded, null)).toBe("degraded");
    expect(degraded.storage.activityHistory.category).toBe("invalid");
    expect(degraded.storage.activityHistory.error).toContain("unsupported version");
  });

  test("reminder settings diagnostics retain technical load detail", () => {
    const degraded: DiagnosticsReport = {
      ...report,
      storage: {
        ...report.storage,
        reminderSettings: {
          status: "unavailable",
          recovery: "retryOrStartNew",
          category: "invalid",
          error: "/private/config/reminder-settings.json: unsupported version 9"
        }
      }
    };

    expect(diagnosticsHealth(degraded, null)).toBe("degraded");
    expect(degraded.storage.reminderSettings.error).toContain("reminder-settings.json");
  });

  test("transport failure is unavailable even with a stale report", () => {
    expect(diagnosticsHealth(report, "IPC failed")).toBe("unavailable");
  });
});
