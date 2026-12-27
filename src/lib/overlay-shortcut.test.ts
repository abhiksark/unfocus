// src/lib/overlay-shortcut.test.ts

import { describe, expect, test } from "bun:test";
import {
  createOverlayKeyGrace,
  isOverlayDismissShortcut,
  OVERLAY_KEY_GRACE_MS
} from "./overlay-shortcut";

const plainKey = {
  altKey: false,
  ctrlKey: false,
  isComposing: false,
  key: " ",
  metaKey: false,
  repeat: false,
  shiftKey: false
};

describe("overlay key grace", () => {
  test("ignores typing carried into a break, then accepts a deliberate key", () => {
    const grace = createOverlayKeyGrace();
    grace.focused(10_000);
    expect(grace.accepts(10_000)).toBe(false);
    expect(grace.accepts(10_000 + OVERLAY_KEY_GRACE_MS - 1)).toBe(false);
    expect(grace.accepts(10_000 + OVERLAY_KEY_GRACE_MS)).toBe(true);
  });

  test("refocusing never restarts the grace", () => {
    const grace = createOverlayKeyGrace();
    grace.focused(0);
    grace.focused(5_000);
    expect(grace.accepts(5_001)).toBe(true);
  });

  test("a key that arrives before any focus report starts the grace", () => {
    const grace = createOverlayKeyGrace();
    expect(grace.accepts(4_000)).toBe(false);
    expect(grace.accepts(4_000 + OVERLAY_KEY_GRACE_MS)).toBe(true);
  });
});

describe("overlay dismiss shortcut", () => {
  test("accepts plain Space and Escape", () => {
    expect(isOverlayDismissShortcut(plainKey)).toBe(true);
    expect(isOverlayDismissShortcut({ ...plainKey, key: "Escape" })).toBe(true);
  });

  test("rejects held, modified, composing, and unrelated keys", () => {
    expect(isOverlayDismissShortcut({ ...plainKey, repeat: true })).toBe(false);
    expect(isOverlayDismissShortcut({ ...plainKey, key: "Escape", repeat: true })).toBe(false);
    expect(isOverlayDismissShortcut({ ...plainKey, shiftKey: true })).toBe(false);
    expect(isOverlayDismissShortcut({ ...plainKey, ctrlKey: true })).toBe(false);
    expect(isOverlayDismissShortcut({ ...plainKey, altKey: true })).toBe(false);
    expect(isOverlayDismissShortcut({ ...plainKey, metaKey: true })).toBe(false);
    expect(isOverlayDismissShortcut({ ...plainKey, isComposing: true })).toBe(false);
    expect(isOverlayDismissShortcut({ ...plainKey, key: "Enter" })).toBe(false);
    expect(isOverlayDismissShortcut({ ...plainKey, key: "a" })).toBe(false);
  });
});
