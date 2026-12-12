// src/lib/overlay-a11y.test.ts
import { describe, expect, test } from "bun:test";
import { render } from "svelte/server";
import { matchingText } from "./test-render";
import { overlayAnnouncement } from "./overlay-a11y";

const { default: BreakOverlay } = await import("./BreakOverlay.svelte");

function overlay(seconds: number, monitorIndex = 0): string {
  return render(BreakOverlay, {
    props: {
      runId: 7, monitorIndex, monitorCount: 2, durationSeconds: 20,
      deadlineMs: Date.now() + seconds * 1_000, onClose: async () => {}
    }
  }).body;
}

describe("overlay accessibility", () => {
  test("renders a named break and an enabled End break control", () => {
    const html = overlay(20);
    expect(matchingText(html, "main", "aria-label")).toEqual(["Eye break"]);
    expect(matchingText(html, 'button[type="button"]:not([disabled]):not([tabindex="-1"])'))
      .toEqual(["End break"]);
  });

  test("keeps the named timer silent and announces only milestones on the first display", () => {
    for (let seconds = 20; seconds > 0; seconds -= 1) {
      if (seconds === 5) continue;
      expect(overlayAnnouncement({ complete: false, secondsLeft: seconds })).toBe("");
    }
    for (const [seconds, label, announcement] of [
      [12, "12 seconds remaining", ""],
      [5, "5 seconds remaining", "Five seconds remain in this break."],
      [0, "Break complete", "Break complete."]
    ] as const) {
      const html = overlay(seconds);
      expect(matchingText(html, '[role="timer"][aria-live="off"]', "aria-label")).toEqual([label]);
      expect(matchingText(html, '[aria-live="polite"]')).toEqual([announcement]);
      expect(matchingText(html, '[role="status"]')[0]).toContain("Eye break started");
    }
    const secondary = overlay(5, 1);
    expect(matchingText(secondary, '[aria-live="polite"]')).toEqual([]);
    expect(matchingText(secondary, '[role="status"]')).toEqual([]);
  });
});
