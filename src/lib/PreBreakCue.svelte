<!-- src/lib/PreBreakCue.svelte -->

<script lang="ts">
  import { readWindowDriftWhisper } from "#lib/focus-switches.ts";
  import {
    preBreakCueAnimationDelayMs,
    preBreakCuePresentationFromRemaining,
    preBreakCueRingProgress,
    preBreakCueSkipAvailable,
    preBreakCueViewFromPresentation,
    type PreBreakCueLayout,
    type PreBreakCueMode,
    type PreBreakCuePlatform
  } from "#lib/pre-break-cue.ts";
  import { createCueSkipController, type CueSkipState } from "#lib/pre-break-cue-skip.ts";
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, tick, untrack } from "svelte";
  import { createCueVisibilityController } from "#lib/pre-break-cue-native.ts";

  type Props = {
    deadlineMs: number;
    mode: PreBreakCueMode;
    platform: PreBreakCuePlatform;
  };

  let { deadlineMs, mode, platform }: Props = $props();
  const driftWhisper = untrack(() => (mode === "drift" ? readWindowDriftWhisper(window) : null));
  const driftTargetLabel = driftWhisper?.targetLabel ?? "Focus";
  const driftMinutes = driftWhisper?.minutesLeft ?? 1;
  const initialRemainingMs = untrack(() => Math.max(0, deadlineMs - Date.now()));
  const { initialStage, initialAnimationDelayMs } = untrack(() => ({
    initialStage: preBreakCuePresentationFromRemaining(initialRemainingMs, mode).stage,
    initialAnimationDelayMs: preBreakCueAnimationDelayMs(initialRemainingMs, mode)
  }));
  const monotonicStartedAtMs = performance.now();
  let monotonicNowMs = $state(monotonicStartedAtMs);
  let remainingMs = $derived(
    Math.max(0, initialRemainingMs - (monotonicNowMs - monotonicStartedAtMs))
  );
  let presentation = $derived(preBreakCuePresentationFromRemaining(remainingMs, mode));
  let animationStage = $state(initialStage);
  let animationDelayMs = $state(initialAnimationDelayMs);
  let view = $derived(preBreakCueViewFromPresentation(platform, presentation, mode));
  let skipState = $state<CueSkipState>("idle");
  let skipError = $state<string | null>(null);
  let skipped = $derived(skipState === "skipped" || skipState === "retracting");
  let nativeVisible = $derived(skipped || presentation.visible);
  let answer = $state<"skip" | "postpone">("skip");
  const skipController = createCueSkipController({
    request: () =>
      invoke(answer === "skip" ? "skip_pre_break_cue" : "postpone_pre_break_cue"),
    changed: (state) => { skipState = state; skipError = null; },
    failed: (error) => { skipError = String(error); console.error("Could not change this break", error); }
  });
  // One answer per cue: keep the first while its request is in flight.
  function answerCue(next: typeof answer) {
    if (skipState !== "idle") return;
    answer = next;
    void skipController.skip();
  }
  let skipFailed = $derived(skipError !== null && answer === "skip");
  let postponeFailed = $derived(skipError !== null && answer === "postpone");
  let ringProgress = $derived(preBreakCueRingProgress(remainingMs, mode));

  let layout = $state<PreBreakCueLayout | null>(null);
  let nativeHandoff = $state(false);
  let skipAvailable = $derived(!!layout && !nativeHandoff && skipState === "idle" && preBreakCueSkipAvailable(remainingMs, mode));
  let layoutRevision = $state(0);
  let retracting = $derived(skipState === "retracting" || (!skipped && (nativeHandoff || (mode !== "scheduled" && presentation.stage === "handoff"))));
  const visibility = untrack(() => createCueVisibilityController({
    prepare: () => invoke<PreBreakCueLayout>("prepare_pre_break_cue"),
    applyLayout: async (prepared) => {
      layout = prepared;
      layoutRevision += 1;
      animationDelayMs = preBreakCueAnimationDelayMs(
        Math.max(0, initialRemainingMs - (performance.now() - monotonicStartedAtMs)), mode
      );
      await tick();
      // Hidden WKWebView suspends RAF and can clamp even a timeout fallback.
      // Flush style/layout synchronously; showing the panel releases its first paint.
      void document.documentElement.getBoundingClientRect();
    },
    setVisible: (visible) => invoke("set_pre_break_cue_visibility", { visible }),
    onError: (error) => console.error("Could not update pre-break cue visibility", error)
  }));

  $effect.pre(() => {
    const stage = presentation.stage;
    if (stage === animationStage) return;
    animationStage = stage;
    if (stage === "handoff") return;
    animationDelayMs = preBreakCueAnimationDelayMs(remainingMs, mode);
  });

  $effect(() => {
    void visibility.setVisible(nativeVisible);
  });

  $effect(() => {
    if (layout && mode !== "drift") {
      void invoke("set_pre_break_cue_interactive", { enabled: skipAvailable })
        .catch((error) => console.error("Could not update cue hit target", error));
    }
  });

  onMount(() => {
    const handoff = () => { nativeHandoff = true; };
    window.addEventListener("unfocus-cue-handoff", handoff);
    const timer = window.setInterval(() => { if (!skipped) monotonicNowMs = performance.now(); }, 50);
    return () => {
      window.clearInterval(timer);
      skipController.dispose();
      window.removeEventListener("unfocus-cue-handoff", handoff);
      void visibility.dispose();
    };
  });
</script>

<main class="cue-surface">
  {#if nativeVisible}
      {#if layout}
        <div
          class="notch-cue"
          class:pill={!layout.isNotched}
          class:retracting
          class:skipped
          style={`--notch-width: ${layout.notchWidth}px; --wing-width: ${layout.wingWidth}px; --shoulder-width: ${layout.shoulderWidth}px; --macos-cue-animation-delay: ${animationDelayMs}ms`}
        >
          {#key `${layoutRevision}-${presentation.stage === "heads-up" ? "heads-up" : "final"}`}
            <div class="notch-shape" class:heads-up={presentation.stage === "heads-up"}>
              <span class="notch-ring">
                {#if mode === "drift"}
                  <span class="drift-status" aria-hidden="true">
                    <svg class="drift-arc" viewBox="0 0 24 24">
                      <path d="M8.5 5 4 9.5 8.5 14"></path>
                      <path d="M4.5 9.5h9a5.5 5.5 0 0 1 0 11H10"></path>
                    </svg>
                    <span class="drift-minutes" data-type-role="native-countdown">{driftMinutes}<span class="notch-unit">m</span></span>
                  </span>
                {:else if skipped}
                  <svg class="skip-check" viewBox="0 0 24 24" aria-hidden="true"><path d="m5 12 4 4 10-10"></path></svg>
                {:else}
                <button type="button" class="cue-button postpone-button" aria-label={postponeFailed ? "Retry moving this break five minutes later" : "Move this break five minutes later"} title={postponeFailed ? `Could not move: ${skipError}` : "Take this break in 5 minutes"} disabled={!skipAvailable} onclick={() => answerCue("postpone")}>+5</button>
                <span class="ring-box">
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <circle class="ring-track" cx="12" cy="12" r="10"></circle>
                    <circle class="ring-progress" cx="12" cy="12" r="10" pathLength="100" style:stroke-dashoffset={100 * (1 - ringProgress)}></circle>
                  </svg>
                </span>
                {/if}
              </span>
              <span class="camera-gap" aria-hidden="true"></span>
              <span class="notch-timing">
                {#if mode === "drift"}
                  <span class="drift-target" title={driftTargetLabel}>{driftTargetLabel}</span>
                {:else if skipped}
                  <span class="skip-confirmation" role="status">{answer === "skip" ? "Skipped" : "In 5 min"}</span>
                {:else}
                  <span class="notch-seconds" data-type-role="native-countdown">{presentation.stage === "heads-up" ? 1 : view.countdown ?? 1}<span class="notch-unit">{presentation.stage === "heads-up" ? "m" : "s"}</span></span>
                  <button type="button" class="cue-button" aria-label={skipFailed ? "Retry skip this break" : "Skip this break"} title={skipFailed ? `Could not skip: ${skipError}` : "Skip this break"} disabled={!skipAvailable} onclick={() => answerCue("skip")}>
                    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m5 4 10 8-10 8zM19 4v16"></path></svg>
                  </button>
                {/if}
              </span>
            </div>
          {/key}
        </div>
      {/if}
  {/if}
</main>

<style>
  .cue-surface {
    display: grid;
    width: 100vw;
    height: 100vh;
    place-items: center;
    overflow: hidden;
    color: var(--ink);
    background: transparent;
    pointer-events: none;
  }

  .notch-cue {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    color: var(--ink);
    font-family: var(--sans);
    pointer-events: none;
  }

  .notch-shape {
    position: relative;
    width: calc(var(--notch-width) + 2 * var(--wing-width));
    height: 100%;
    border-radius: 0 0 12px 12px;
    background: #000000;
    animation: notch-expand 350ms cubic-bezier(0.22, 0.85, 0.3, 1) both;
    animation-delay: var(--macos-cue-animation-delay);
  }

  .notch-shape::before,
  .notch-shape::after {
    content: "";
    position: absolute;
    top: 0;
    width: var(--shoulder-width);
    height: var(--shoulder-width);
    background: radial-gradient(circle at 0 100%, transparent var(--shoulder-width), #000000 calc(var(--shoulder-width) + 0.5px));
  }

  .notch-shape::before { left: calc(-1 * var(--shoulder-width)); }
  .notch-shape::after { right: calc(-1 * var(--shoulder-width)); transform: scaleX(-1); }

  .camera-gap {
    position: absolute;
    inset: 0 auto 0 50%;
    width: var(--notch-width);
    transform: translateX(-50%);
    z-index: 1;
    background: #000000;
    border-radius: 0 0 12px 12px;
  }

  .notch-shape.heads-up {
    animation-name: notch-heads-up;
    animation-duration: 4s;
    animation-timing-function: linear;
  }

  .pill .notch-shape {
    border-radius: 18px;
    overflow: hidden;
  }

  .retracting .notch-shape {
    animation: notch-retract 350ms cubic-bezier(0.4, 0, 1, 1) both;
  }

  .notch-ring,
  .notch-timing {
    position: absolute;
    top: 0;
    width: var(--wing-width);
    height: 100%;
    display: flex;
    justify-content: center;
    align-items: center;
    min-width: 0;
  }

  .notch-ring { left: 0; padding: 0 3px; }

  /* Mirrors the timing width, so both targets sit at their wing's outer edge.
     Keep in step with the native hit test in pre_break_cue/interaction.rs. */
  .ring-box {
    display: grid;
    place-items: center;
    width: 31px;
    flex: 0 0 31px;
  }

  .notch-ring svg {
    width: 24px;
    height: 24px;
    fill: none;
    stroke-width: 2;
    stroke-linecap: round;
    transform: rotate(-90deg);
  }

  .ring-track { stroke: var(--accent); opacity: 0.2; }
  .ring-progress { stroke: var(--accent); stroke-dasharray: 100; transition: stroke-dashoffset 50ms linear; }

  .notch-timing {
    right: 0;
    padding: 0 3px;
    font-size: 15px;
    font-weight: 500;
    line-height: 1;
    white-space: nowrap;
  }

  .notch-seconds {
    font-family: var(--sans);
    font-variant-numeric: tabular-nums;
    width: 31px;
    flex: 0 0 31px;
    text-align: center;
  }

  .notch-unit { color: var(--ink-2); font-size: 12px; font-weight: 400; }

  .cue-button {
    display: grid;
    place-items: center;
    width: 27px;
    height: 30px;
    flex: 0 0 27px;
    padding: 0;
    border: 0;
    border-radius: var(--r-button);
    color: var(--ink);
    background: transparent;
    pointer-events: auto;
    cursor: pointer;
    transition: color 120ms ease, background 120ms ease, transform 90ms ease;
  }
  .postpone-button { font-family: var(--sans); font-size: 13px; font-weight: 500; font-variant-numeric: tabular-nums; line-height: 1; }
  .cue-button:disabled { pointer-events: none; cursor: default; }
  .cue-button:hover:not(:disabled) { color: var(--accent); background: color-mix(in srgb, var(--accent) 16%, #000); }
  .cue-button:active:not(:disabled) { transform: scale(0.92); background: color-mix(in srgb, var(--accent) 28%, #000); }
  .cue-button:focus-visible { outline: 1px solid var(--accent); outline-offset: -2px; }
  .cue-button svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; }
  .notch-ring .skip-check { width: 17px; height: 17px; transform: none; stroke: var(--accent); }
  .skip-confirmation { color: var(--accent); font-size: 12px; font-weight: 400; }
  .skipped:not(.retracting) .notch-shape { animation: none; }

  .drift-status {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 3px;
    min-width: 0;
    padding: 0 4px;
  }

  .notch-ring .drift-arc {
    width: 15px;
    height: 15px;
    flex: 0 0 15px;
    transform: none;
    stroke: var(--warn);
    stroke-width: 1.5;
    stroke-linejoin: round;
  }

  .drift-minutes {
    color: var(--ink);
    font-family: var(--sans);
    font-size: 14px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    line-height: 1;
    white-space: nowrap;
  }

  .drift-target {
    display: block;
    max-width: 100%;
    padding: 0 3px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--ink);
    font-size: 12px;
    font-weight: 500;
    line-height: 1.2;
    text-align: center;
  }


  @keyframes notch-expand {
    from { width: var(--notch-width); }
    to { width: calc(var(--notch-width) + 2 * var(--wing-width)); }
  }

  @keyframes notch-heads-up {
    0%, 100% { width: var(--notch-width); }
    0% { animation-timing-function: cubic-bezier(0.22, 0.85, 0.3, 1); }
    8.75%, 91.25% { width: calc(var(--notch-width) + 2 * var(--wing-width)); }
    91.25% { animation-timing-function: cubic-bezier(0.4, 0, 1, 1); }
  }

  @keyframes notch-heads-up-fade {
    0%, 100% { opacity: 0; }
    3%, 97% { opacity: 1; }
  }

  @keyframes notch-retract {
    from { width: calc(var(--notch-width) + 2 * var(--wing-width)); }
    to { width: var(--notch-width); }
  }

  @keyframes cue-content-arrive {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .ring-progress { transition: none; }
    .cue-button:active:not(:disabled) { transform: none; }
    .notch-shape,
    .notch-shape.heads-up {
      animation: cue-content-arrive 120ms linear both;
    }

    .notch-shape.heads-up {
      animation: notch-heads-up-fade 4s linear both;
      animation-delay: var(--macos-cue-animation-delay);
    }

    .retracting .notch-shape {
      animation: cue-content-arrive 120ms linear reverse both;
    }

  }
</style>
