// src/lib/overlay-clock.test.ts
import { describe, expect, test } from "bun:test";
import {
  anchorFromRemaining,
  createOverlayClock,
  formatCountdown,
  presentationOffset,
  remainingAt
} from "./overlay-clock";

describe("overlay clock", () => {
  test("uses wall time only to establish the initial monotonic anchor", () => {
    const anchor = createOverlayClock(20, 120_000, 105_000, 500);
    expect(anchor.initialRemainingMs).toBe(15_000);
    expect(remainingAt(anchor, 3_000)).toBe(12_500);
    expect(presentationOffset(anchor)).toBe(5_000);
  });

  test("a staged window holds the full countdown until the native clock starts", () => {
    const early = createOverlayClock(3, 108_000, 100_000, 0);
    const later = createOverlayClock(3, 108_000, 103_500, 3_500);
    expect(remainingAt(early, 3_500)).toBe(3_000);
    expect(remainingAt(later, 3_500)).toBe(3_000);
    const revealed = anchorFromRemaining(3_000, 3_000, 3_500);
    expect(remainingAt(revealed, 6_499)).toBe(1);
    expect(remainingAt(revealed, 6_500)).toBe(0);
  });

  test("clamps late loading and backwards monotonic samples", () => {
    const late = createOverlayClock(8, 100, 200, 50);
    expect(remainingAt(late, 100)).toBe(0);

    const native = anchorFromRemaining(8_000, 6_000, 500);
    expect(remainingAt(native, 400)).toBe(6_000);
    expect(remainingAt(native, 7_000)).toBe(0);
  });

  test("short breaks show the timer and controls through the full countdown", () => {
    for (const seconds of [3, 4, 5]) {
      const clock = createOverlayClock(seconds, 100_000, 80_000, 0);
      expect(presentationOffset(clock)).toBeGreaterThanOrEqual(2_400);
      expect(remainingAt(clock, 0)).toBe(seconds * 1_000);
    }
    expect(presentationOffset(createOverlayClock(20, 100_000, 80_000, 0))).toBe(0);
  });

  test("formats a stable countdown", () => {
    expect(formatCountdown(0)).toBe("00:00");
    expect(formatCountdown(65)).toBe("01:05");
  });
});
