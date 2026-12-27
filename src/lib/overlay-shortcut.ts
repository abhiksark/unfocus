// src/lib/overlay-shortcut.ts

/**
 * A break takes keyboard focus while someone may still be typing. Keys in this
 * window were almost certainly meant for the app underneath, so they must not
 * end the break. The End break button works throughout.
 */
export const OVERLAY_KEY_GRACE_MS = 1_500;

/** Times the grace from first focus, not from page load behind a hidden window. */
export function createOverlayKeyGrace() {
  let focusedAtMs: number | null = null;
  return {
    focused(nowMs: number) {
      focusedAtMs ??= nowMs;
    },
    /** A key proves focus, so one that arrives unannounced starts the grace. */
    accepts(nowMs: number): boolean {
      focusedAtMs ??= nowMs;
      return nowMs - focusedAtMs >= OVERLAY_KEY_GRACE_MS;
    }
  };
}

export function isOverlayDismissShortcut(
  event: Pick<
    KeyboardEvent,
    "altKey" | "ctrlKey" | "isComposing" | "key" | "metaKey" | "repeat" | "shiftKey"
  >
): boolean {
  if (event.repeat || event.isComposing) return false;
  if (event.key === "Escape") return true;

  return (
    event.key === " " &&
    !event.altKey &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.shiftKey
  );
}
