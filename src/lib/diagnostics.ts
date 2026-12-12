// src/lib/diagnostics.ts
import type { StorageDiagnostic } from "./storage-health";

export type MonitorReport = {
  name: string | null;
  x: number;
  y: number;
  width: number;
  height: number;
  scaleFactor: number;
};

/** Discriminated backend from Rust; never invent support from environment alone. */
export type ProbeBackend =
  | { kind: "x11" }
  | { kind: "quartz" }
  | { kind: "win32" }
  | { kind: "sway"; version: string; candidate: boolean }
  | { kind: "unsupported" };

export type ProbeDiagnosticStatus = "pending" | "available" | "failed";

export type DiagnosticsReport = {
  operatingSystem: string;
  sessionType: string | null;
  desktop: string | null;
  display: string | null;
  monitors: MonitorReport[];
  monitorError: string | null;
  idleSeconds: number | null;
  idleError: string | null;
  idleStatus: ProbeDiagnosticStatus;
  activeWindowFullscreen: boolean | null;
  fullscreenError: string | null;
  fullscreenStatus: ProbeDiagnosticStatus;
  /** Present on current builds; older reports may omit it. */
  probeBackend?: ProbeBackend | null;
  storage: {
    activityHistory: StorageDiagnostic;
    breakLedger: StorageDiagnostic;
    reminderSettings: StorageDiagnostic;
  };
  tray: {
    available: boolean;
    error: string | null;
  };
};

export type DiagnosticsHealth = "connecting" | "healthy" | "degraded" | "unavailable";

export function diagnosticsHealth(
  report: DiagnosticsReport | null,
  transportError: string | null
): DiagnosticsHealth {
  if (transportError) return "unavailable";
  if (!report) return "connecting";
  if (
    !report.tray.available ||
    report.monitorError ||
    report.idleError ||
    report.fullscreenError ||
    report.storage.activityHistory.status === "unavailable" ||
    report.storage.breakLedger.status === "unavailable" ||
    report.storage.reminderSettings.status === "unavailable" ||
    report.tray.error
  ) {
    return "degraded";
  }
  return "healthy";
}

export function diagnosticsHealthLabel(health: DiagnosticsHealth): string {
  switch (health) {
    case "healthy":
      return "Live";
    case "degraded":
      return "Degraded";
    case "unavailable":
      return "Unavailable";
    default:
      return "Connecting";
  }
}

function reportedBackend(report: DiagnosticsReport): ProbeBackend {
  if (report.probeBackend) return report.probeBackend;
  // Older builds omitted the backend field.
  if (report.operatingSystem === "macos") return { kind: "quartz" };
  if (report.operatingSystem === "windows") return { kind: "win32" };
  if (report.operatingSystem === "linux" && report.sessionType?.trim().toLowerCase() === "x11") {
    return { kind: "x11" };
  }
  return { kind: "unsupported" };
}

const probeSources = {
  x11: { name: "X11", idle: "XScreenSaver extension", fullscreen: "EWMH window state" },
  quartz: { name: "Quartz", idle: "Quartz event source", fullscreen: "Quartz window list" },
  win32: { name: "Win32", idle: "Win32 last input", fullscreen: "Win32 foreground window" },
  sway: { name: "Sway", idle: "Wayland idle notifier", fullscreen: "Sway window tree" },
  unsupported: { name: "Unsupported", idle: "Unsupported", fullscreen: "Unsupported" }
};

export function probeBackend(report: DiagnosticsReport | null) {
  if (!report) return { name: "native probes", idle: "Connecting…", fullscreen: "Connecting…" };
  const backend = reportedBackend(report);
  const source = probeSources[backend.kind];
  if (backend.kind === "sway") {
    return { ...source, name: `Sway ${backend.version}${backend.candidate ? " (candidate)" : ""}` };
  }
  if (backend.kind === "unsupported") {
    const platform = report.sessionType?.trim() || report.operatingSystem;
    return { ...source, name: `${platform} (unsupported)` };
  }
  return source;
}
