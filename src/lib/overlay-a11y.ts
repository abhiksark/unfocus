// src/lib/overlay-a11y.ts
export type OverlayAnnouncementInput = {
  complete: boolean;
  secondsLeft: number;
};

/**
 * Spoken announcements for the break overlay.
 * Must stay sparse: never announce every second of the countdown.
 */
export function overlayAnnouncement(input: OverlayAnnouncementInput): string {
  if (input.complete) return "Break complete.";
  if (input.secondsLeft === 5) return "Five seconds remain in this break.";
  return "";
}

/**
 * Countdown lives on a timer role with aria-live="off" so assistive tech does
 * not speak every second. The label still exposes remaining time for query.
 */
export function overlayCountdownLabel(
  complete: boolean,
  secondsLeft: number
): string {
  if (complete) return "Break complete";
  return `${secondsLeft} seconds remaining`;
}
