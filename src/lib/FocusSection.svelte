<!-- src/lib/FocusSection.svelte -->

<script lang="ts">
  import {
    focusBlockSegments,
    focusEditorialCopy,
    syncInputDraft,
    type FocusPreferencesInput,
    type FocusSwitchSummary
  } from "$lib/focus-switches";
  import type { RefreshState } from "$lib/refresh-state";
  import type { StorageLoadHealth } from "$lib/storage-health";

  type Props = {
    focusSwitchRefresh: RefreshState<FocusSwitchSummary>;
    focusSwitchStorageHealth: StorageLoadHealth | null;
    focusSwitchRecoveryPending: "retry" | "startNew" | null;
    focusSwitchRecoveryError: "operation" | "followUp" | null;
    focusMutationError: string | null;
    dayStartHour: number;
    onRetryFocusSwitchHistory: () => void;
    onStartNewFocusSwitchHistory: () => void;
    onSavePreferences: (preferences: FocusPreferencesInput) => Promise<void> | void;
    onSnoozeWhisper: (minutes: number) => Promise<void> | void;
    onAddImpulse: (text: string) => Promise<boolean> | void;
    onRemoveImpulse: (id: number) => Promise<void> | void;
    onClearImpulses: () => Promise<void> | void;
  };

  let {
    focusSwitchRefresh,
    focusSwitchStorageHealth,
    focusSwitchRecoveryPending,
    focusSwitchRecoveryError,
    focusMutationError,
    dayStartHour,
    onRetryFocusSwitchHistory,
    onStartNewFocusSwitchHistory,
    onSavePreferences,
    onSnoozeWhisper,
    onAddImpulse,
    onRemoveImpulse,
    onClearImpulses
  }: Props = $props();

  let taskDraft = $state("");
  let taskInputFocused = $state(false);
  let pendingTaskCommit = $state<string | null>(null);
  let impulseDraft = $state("");
  let impulseInputFocused = $state(false);
  let parkedExpanded = $state(false);
  let nowMs = $state(Date.now());

  const summary = $derived(
    focusSwitchRefresh.status === "fresh" || focusSwitchRefresh.status === "stale"
      ? focusSwitchRefresh.data
      : null
  );
  const storageUnavailable = $derived(
    focusSwitchStorageHealth?.status === "unavailable"
  );
  const editorial = $derived(summary ? focusEditorialCopy(summary) : null);
  const segments = $derived(summary ? focusBlockSegments(summary) : []);
  const pinnedAppSet = $derived(
    new Set((summary?.anchorApps ?? []).map((app) => app.toLowerCase()))
  );
  const unpinnedRecentApps = $derived(
    (summary?.recentApps ?? []).filter((app) => !pinnedAppSet.has(app.toLowerCase()))
  );
  const atPinnedAppCap = $derived((summary?.anchorApps.length ?? 0) >= 4);
  const isWhisperSnoozed = $derived(
    summary?.whisperSnoozedUntilMs !== null &&
      summary?.whisperSnoozedUntilMs !== undefined &&
      summary.whisperSnoozedUntilMs > nowMs
  );
  const recoveryFeedback = $derived(
    focusSwitchRecoveryError === "operation"
      ? "Could not update local focus history. The break timer is unaffected."
      : focusSwitchRecoveryError === "followUp"
        ? "Focus history was updated, but its current state could not be refreshed."
        : null
  );

  $effect(() => {
    const committed = summary?.anchorTask ?? "";
    if (pendingTaskCommit !== null) {
      if (committed === pendingTaskCommit) {
        pendingTaskCommit = null;
      }
      return;
    }
    taskDraft = syncInputDraft(taskDraft, committed, taskInputFocused);
  });

  $effect(() => {
    summary;
    impulseDraft = syncInputDraft(impulseDraft, "", impulseInputFocused);
  });

  $effect(() => {
    if (!summary || summary.parkedImpulses.length === 0) {
      parkedExpanded = false;
    }
  });

  $effect(() => {
    const untilMs = summary?.whisperSnoozedUntilMs;
    nowMs = Date.now();
    if (!untilMs || untilMs <= nowMs) return;
    const interval = window.setInterval(() => {
      nowMs = Date.now();
    }, 5_000);
    return () => window.clearInterval(interval);
  });

  function currentTzOffsetMinutes(): number {
    const offset = -new Date().getTimezoneOffset();
    return offset === 0 ? 0 : offset;
  }

  function formatMmSs(totalSeconds: number): string {
    const safe = Number.isFinite(totalSeconds) && totalSeconds > 0 ? Math.floor(totalSeconds) : 0;
    const mins = Math.floor(safe / 60);
    const secs = safe % 60;
    return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  }

  async function savePreferences(
    overrides: Partial<
      Pick<
        FocusPreferencesInput,
        "dailyGoalBlocks" | "driftWhisperEnabled" | "anchorTask" | "anchorApps"
      >
    >
  ): Promise<void> {
    if (!summary) return;
    const nextGoal = Math.max(
      1,
      Math.min(8, Math.floor(overrides.dailyGoalBlocks ?? summary.dailyGoalBlocks))
    );
    await onSavePreferences({
      dailyGoalBlocks: nextGoal,
      driftWhisperEnabled: overrides.driftWhisperEnabled ?? summary.driftWhisperEnabled,
      anchorTask: overrides.anchorTask ?? summary.anchorTask,
      anchorApps: overrides.anchorApps ?? summary.anchorApps,
      tzOffsetMinutes: currentTzOffsetMinutes(),
      dayStartHour
    });
  }

  async function commitTaskDraft(raw: string): Promise<void> {
    if (!summary) return;
    const nextTask = raw.trim();
    if (nextTask === summary.anchorTask.trim() || nextTask === pendingTaskCommit) {
      taskDraft = summary.anchorTask;
      return;
    }
    pendingTaskCommit = nextTask;
    taskDraft = nextTask;
    try {
      await savePreferences({ anchorTask: nextTask });
    } finally {
      pendingTaskCommit = null;
    }
  }

  function handleTaskKeydown(event: KeyboardEvent): void {
    if (event.key === "Enter") {
      event.preventDefault();
      void commitTaskDraft(taskDraft);
      (event.currentTarget as HTMLInputElement).blur();
    } else if (event.key === "Escape") {
      event.preventDefault();
      taskDraft = summary?.anchorTask ?? "";
      taskInputFocused = false;
      (event.currentTarget as HTMLInputElement).blur();
    }
  }

  async function clearTaskDraft(): Promise<void> {
    taskDraft = "";
    await commitTaskDraft("");
  }

  async function toggleAppAnchor(app: string, pinned: boolean): Promise<void> {
    if (!summary) return;
    const lower = app.toLowerCase();
    if (pinned) {
      const nextApps = summary.anchorApps.filter((entry) => entry.toLowerCase() !== lower);
      await savePreferences({ anchorApps: nextApps });
      return;
    }
    if (summary.anchorApps.length >= 4 || pinnedAppSet.has(lower)) return;
    await savePreferences({ anchorApps: [...summary.anchorApps, app] });
  }

  async function submitImpulse(): Promise<void> {
    const text = impulseDraft.trim();
    if (!text) return;
    impulseDraft = "";
    await onAddImpulse(text);
  }

  async function stepGoal(delta: -1 | 1): Promise<void> {
    if (!summary) return;
    const nextGoal = Math.max(1, Math.min(8, summary.dailyGoalBlocks + delta));
    if (nextGoal === summary.dailyGoalBlocks) return;
    await savePreferences({ dailyGoalBlocks: nextGoal });
  }
</script>

<section class="section focus-section" aria-labelledby="focus-title">
  <div class="focus-head">
    <div class="focus-label-group">
      <svg class="focus-glyph" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M2.5 5.5V3.5a1 1 0 0 1 1-1h2M10.5 2.5h2a1 1 0 0 1 1 1v2M13.5 10.5v2a1 1 0 0 1-1 1h-2M5.5 13.5h-2a1 1 0 0 1-1-1v-2" />
        <circle cx="8" cy="8" r="2" />
      </svg>
      <h2 id="focus-title" class="t-label">Focus</h2>
    </div>

    {#if summary && !storageUnavailable}
      <div class="momentum-group">
        <span class="momentum-count t-micro" class:is-muted={summary.streakDays <= 0}>
          {summary.streakDays > 0 ? `${summary.streakDays}d momentum` : "0d momentum"}
        </span>
        <span
          class="crescents"
          role="img"
          aria-label={`${summary.restCrescents} of 2 Rest Crescents banked`}
          title={`${summary.restCrescents} of 2 Rest Crescents banked — shields your momentum if a day is missed`}
        >
          {#each [0, 1] as index (index)}
            {@const banked = index < summary.restCrescents}
            <svg
              class="crescent"
              class:is-banked={banked}
              viewBox="0 0 16 16"
              aria-hidden="true"
            >
              <path d="M10.32 3.02A5.5 5.5 0 1 1 4.11 11.89A6.2 6.2 0 0 0 10.32 3.02Z" />
            </svg>
          {/each}
        </span>
      </div>
    {/if}
  </div>

  {#if recoveryFeedback}
    <p class="t-micro is-error" role="status">{recoveryFeedback}</p>
  {/if}

  {#if storageUnavailable}
    <div class="focus-unavailable" role="status">
      <p class="t-label">Local focus history unavailable</p>
      <p class="t-micro">
        Unfocus could not read local focus history. Reminder timing is unaffected. You can retry without restarting your timer.
      </p>
      <div class="recovery-actions">
        <button
          class="btn-ghost"
          type="button"
          onclick={onRetryFocusSwitchHistory}
          disabled={focusSwitchRecoveryPending !== null}
        >
          {focusSwitchRecoveryPending === "retry" ? "Retrying…" : "Retry"}
        </button>
        {#if focusSwitchStorageHealth?.recovery === "retryOrStartNew"}
          <button
            class="btn-ghost"
            type="button"
            onclick={onStartNewFocusSwitchHistory}
            disabled={focusSwitchRecoveryPending !== null}
          >
            {focusSwitchRecoveryPending === "startNew" ? "Starting…" : "Start new"}
          </button>
        {/if}
      </div>
    </div>
  {:else if summary && editorial}
    {#if focusSwitchRefresh.status === "stale"}
      <p class="t-micro refresh-warning" role="status">
        Focus status is unavailable right now; last known progress shown. The break timer is unaffected.
      </p>
    {/if}

    {#if focusMutationError}
      <p class="t-micro is-error" role="status">{focusMutationError}</p>
    {/if}

    <div class="focus-copy" aria-live="polite" aria-atomic="true">
      <h3 class="focus-headline" data-type-role="reflective-display">
        {editorial.headline}{#if editorial.accentPart}{" "}<span class="focus-headline-accent">{editorial.accentPart}</span>{/if}
      </h3>
      <p class="t-lead focus-subtitle">{editorial.subtitle}</p>
    </div>

    <div class="horizon">
      <div
        class="horizon-track"
        style={`--goal-blocks: ${segments.length}`}
        role="img"
        aria-label={`Focus horizon: ${summary.todayBlocks} of ${summary.dailyGoalBlocks} blocks banked, current block ${formatMmSs(summary.inProgressSeconds)} of ${formatMmSs(summary.blockTargetSeconds)}`}
      >
        {#each segments as segment, index (index)}
          <span class={`horizon-segment is-${segment.state}`}>
            {#if segment.state === "done"}
              <i class="horizon-fill" style="width: 100%"></i>
            {:else if segment.state === "steady" || segment.state === "holding"}
              <i class="horizon-fill" style={`width: ${segment.fillPercent}%`}></i>
            {/if}
          </span>
        {/each}
      </div>
      <div class="horizon-caption" data-type-role="mono">
        <span>{summary.todayBlocks} of {summary.dailyGoalBlocks} blocks banked</span>
        <span>{formatMmSs(summary.inProgressSeconds)} / {formatMmSs(summary.blockTargetSeconds)}</span>
      </div>
    </div>

    <div class="anchor-block">
      <div class="anchor-field">
        <label class="anchor-label" for="focus-anchor-task">One thing</label>
        <div class="inline-input-row">
          <input
            id="focus-anchor-task"
            class="inline-input"
            type="text"
            maxlength={80}
            autocomplete="off"
            placeholder="What's the one thing right now?"
            bind:value={taskDraft}
            onfocus={() => { taskInputFocused = true; }}
            onblur={() => {
              taskInputFocused = false;
              void commitTaskDraft(taskDraft);
            }}
            onkeydown={handleTaskKeydown}
          />
          {#if taskDraft.length > 0}
            <button
              type="button"
              class="icon-clear"
              aria-label="Clear focus target"
              title="Clear focus target"
              onmousedown={(event) => event.preventDefault()}
              onclick={() => void clearTaskDraft()}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M4.5 4.5 11.5 11.5M11.5 4.5 4.5 11.5" />
              </svg>
            </button>
          {/if}
        </div>
      </div>

      {#if summary.anchorApps.length > 0 || unpinnedRecentApps.length > 0}
        <div class="app-tokens" role="group" aria-label="Focus app anchors">
          {#each summary.anchorApps as app (app)}
            <button
              type="button"
              class="app-token is-pinned"
              class:is-live={summary.focusState === "steady" && summary.currentApp?.toLowerCase() === app.toLowerCase()}
              aria-pressed="true"
              aria-label={`Unpin ${app}`}
              title={`Pinned anchor — click to unpin ${app}`}
              onclick={() => void toggleAppAnchor(app, true)}
            >
              <svg class="token-icon" viewBox="0 0 16 16" aria-hidden="true">
                <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
                <path d="M2 5.5h12M5 8.5l1.5 1.25L5 11M8 11h2.5" />
              </svg>
              <span>{app}</span>
            </button>
          {/each}
          {#each unpinnedRecentApps as app (app)}
            <button
              type="button"
              class="app-token"
              aria-pressed="false"
              disabled={atPinnedAppCap}
              aria-label={atPinnedAppCap ? `Up to 4 pinned apps (${app})` : `Pin ${app} as focus anchor`}
              title={atPinnedAppCap ? "Up to 4 pinned apps" : `Pin ${app}`}
              onclick={() => void toggleAppAnchor(app, false)}
            >
              <svg class="token-icon" viewBox="0 0 16 16" aria-hidden="true">
                <path d="M8 3.5v9M3.5 8h9" />
              </svg>
              <span>{app}</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>

    <div class="impulse-catcher">
      <form
        class="impulse-form"
        onsubmit={(event) => {
          event.preventDefault();
          void submitImpulse();
        }}
      >
        <label class="sr-only" for="focus-impulse-input">Park an impulse for your next break</label>
        <div class="inline-input-row impulse-row">
          <svg class="impulse-icon" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M4.5 2.5h7a1 1 0 0 1 1 1v10l-4.5-2.75L3.5 13.5v-10a1 1 0 0 1 1-1Z" />
          </svg>
          <input
            id="focus-impulse-input"
            class="inline-input"
            type="text"
            maxlength={140}
            autocomplete="off"
            placeholder="Park an impulse for your next break…"
            bind:value={impulseDraft}
            onfocus={() => { impulseInputFocused = true; }}
            onblur={() => { impulseInputFocused = false; }}
          />
          {#if summary.parkedImpulses.length > 0}
            <button
              type="button"
              class="btn-text parked-toggle"
              aria-expanded={parkedExpanded}
              aria-controls="focus-parked-list"
              onclick={() => { parkedExpanded = !parkedExpanded; }}
            >
              {summary.parkedImpulses.length} parked
            </button>
          {/if}
        </div>
      </form>

      {#if parkedExpanded && summary.parkedImpulses.length > 0}
        <div id="focus-parked-list" class="parked-drawer">
          <div class="parked-drawer-head">
            <span class="t-micro">Waiting for your next break</span>
            <button
              type="button"
              class="btn-link"
              onclick={() => { void onClearImpulses(); }}
            >
              Clear all
            </button>
          </div>
          <ul class="parked-list">
            {#each summary.parkedImpulses as item (item.id)}
              <li class="parked-item">
                <span class="parked-text">{item.text}</span>
                <button
                  type="button"
                  class="icon-clear"
                  aria-label={`Dismiss parked impulse: ${item.text}`}
                  title="Dismiss"
                  onclick={() => { void onRemoveImpulse(item.id); }}
                >
                  <svg viewBox="0 0 16 16" aria-hidden="true">
                    <path d="M4.5 4.5 11.5 11.5M11.5 4.5 4.5 11.5" />
                  </svg>
                </button>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    </div>

    <div class="focus-controls">
      <div class="goal-stepper" role="group" aria-label="Daily focus goal">
        <span class="control-label">Daily goal</span>
        <div class="stepper-controls">
          <button
            type="button"
            class="stepper-btn"
            aria-label="Decrease daily focus goal"
            disabled={summary.dailyGoalBlocks <= 1}
            onclick={() => void stepGoal(-1)}
          >
            −
          </button>
          <span class="stepper-value" data-type-role="mono">
            {summary.dailyGoalBlocks} {summary.dailyGoalBlocks === 1 ? "block" : "blocks"}
          </span>
          <button
            type="button"
            class="stepper-btn"
            aria-label="Increase daily focus goal"
            disabled={summary.dailyGoalBlocks >= 8}
            onclick={() => void stepGoal(1)}
          >
            +
          </button>
        </div>
      </div>

      <div class="whisper-controls">
        <label class="whisper-toggle">
          <input
            type="checkbox"
            checked={summary.driftWhisperEnabled}
            onchange={(event) => void savePreferences({ driftWhisperEnabled: event.currentTarget.checked })}
          />
          Drift whisper
        </label>
        <button
          type="button"
          class="btn-text snooze-btn"
          disabled={!summary.driftWhisperEnabled && !isWhisperSnoozed}
          onclick={() => void onSnoozeWhisper(isWhisperSnoozed ? 0 : 30)}
        >
          {isWhisperSnoozed ? "Unsnooze" : "Snooze 30m"}
        </button>
      </div>
    </div>
  {:else if focusSwitchRefresh.status === "unavailable"}
    <p class="t-micro is-error" role="status">
      Focus tracking is unavailable right now. The break timer is unaffected.
    </p>
  {:else}
    <p class="t-micro" role="status">Reading local focus horizon…</p>
  {/if}
</section>

<style>
  .focus-section {
    display: flex;
    flex-direction: column;
    gap: var(--s4);
  }

  .focus-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--s2) var(--s4);
  }

  .focus-label-group {
    display: inline-flex;
    align-items: center;
    gap: var(--s2);
    color: var(--ink-2);
  }

  .focus-glyph {
    width: 15px;
    height: 15px;
    flex: 0 0 auto;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .t-label {
    margin: 0;
    color: var(--ink-2);
    font-size: 0.8rem;
    font-weight: 500;
  }

  .t-lead {
    margin: 0;
    color: var(--ink-2);
    font-size: 1rem;
    line-height: 1.5;
  }

  .t-micro {
    margin: 0;
    color: var(--ink-3);
    font-size: 0.75rem;
    line-height: 1.45;
  }

  .momentum-group {
    display: inline-flex;
    align-items: center;
    gap: var(--s2);
  }

  .momentum-count {
    color: var(--ink-2);
    font-variant-numeric: tabular-nums;
  }

  .momentum-count.is-muted {
    color: var(--ink-3);
  }

  .crescents {
    display: inline-flex;
    align-items: center;
    gap: var(--s1);
  }

  .crescent {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: var(--ink-3);
    stroke-width: 1.5;
    stroke-linejoin: round;
  }

  .crescent.is-banked {
    fill: var(--accent);
    stroke: var(--accent);
    stroke-width: 1;
  }

  .focus-copy {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }

  .focus-headline {
    margin: 0;
    max-width: 28ch;
    color: var(--ink);
    font-size: clamp(1.55rem, 3.2vw, 2.05rem);
    font-weight: 450;
    letter-spacing: -0.008em;
    line-height: 1.15;
  }

  .focus-headline-accent {
    color: var(--warn);
  }

  .focus-subtitle {
    max-width: 60ch;
  }

  .horizon {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }

  .horizon-track {
    display: grid;
    grid-template-columns: repeat(var(--goal-blocks), minmax(0, 1fr));
    gap: var(--s1);
  }

  .horizon-segment {
    position: relative;
    height: 8px;
    overflow: hidden;
    border-radius: 2px;
  }

  .horizon-segment.is-empty {
    box-shadow: inset 0 0 0 1px var(--line);
  }

  .horizon-segment.is-steady,
  .horizon-segment.is-holding {
    box-shadow: inset 0 0 0 1px var(--line-2);
  }

  .horizon-fill {
    display: block;
    height: 100%;
    border-radius: 2px;
    transition: width 300ms linear;
  }

  .horizon-segment.is-done .horizon-fill,
  .horizon-segment.is-steady .horizon-fill {
    background: var(--accent);
  }

  .horizon-segment.is-holding .horizon-fill {
    background: var(--warn);
  }

  .horizon-caption {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: var(--s1) var(--s3);
    color: var(--ink-2);
    font-size: 0.75rem;
  }

  .anchor-block {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }

  .anchor-field {
    display: flex;
    flex-direction: column;
    gap: var(--s1);
  }

  .anchor-label {
    color: var(--ink-3);
    font-size: 0.75rem;
    font-weight: 500;
  }

  .inline-input-row {
    display: flex;
    align-items: center;
    gap: var(--s2);
    border: 1px solid var(--line-2);
    border-radius: var(--r-control);
    padding: 0 var(--s2) 0 var(--s3);
    background: #0c130f;
  }

  .inline-input-row:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px rgba(127, 215, 154, 0.18);
  }

  .inline-input {
    width: 100%;
    min-width: 0;
    border: 0;
    outline: 0;
    padding: 9px 0;
    color: var(--ink);
    background: transparent;
    font: inherit;
    font-size: 0.875rem;
  }

  .inline-input::placeholder {
    color: var(--ink-3);
    opacity: 1;
  }

  button {
    border: 0;
    border-radius: var(--r-button);
    font: inherit;
    cursor: pointer;
  }

  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  button:disabled {
    cursor: not-allowed;
    opacity: 0.52;
  }

  .icon-clear {
    display: grid;
    width: 28px;
    height: 28px;
    flex: 0 0 28px;
    place-items: center;
    padding: 0;
    color: var(--ink-3);
    background: transparent;
  }

  .icon-clear:hover:not(:disabled) {
    color: var(--ink);
  }

  .icon-clear svg,
  .token-icon,
  .impulse-icon {
    width: 14px;
    height: 14px;
    flex: 0 0 auto;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .app-tokens {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s2);
  }

  .app-token {
    display: inline-flex;
    min-height: 30px;
    align-items: center;
    gap: 6px;
    border: 1px dashed var(--line-2);
    border-radius: var(--r-button);
    padding: 4px var(--s3);
    color: var(--ink-2);
    background: transparent;
    font-size: 0.78rem;
    font-weight: 500;
  }

  .app-token:hover:not(:disabled) {
    border-color: var(--ink-3);
    color: var(--ink);
  }

  .app-token.is-pinned {
    border-style: solid;
    border-color: var(--line-2);
    color: var(--ink);
    background: #101813;
  }

  .app-token.is-pinned:hover:not(:disabled) {
    border-color: var(--ink-3);
  }

  .app-token.is-pinned.is-live {
    border-color: color-mix(in srgb, var(--accent) 55%, var(--line-2));
  }

  .app-token.is-pinned.is-live .token-icon {
    color: var(--accent);
  }

  .impulse-catcher {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }

  .impulse-row {
    padding-left: var(--s3);
  }

  .impulse-icon {
    color: var(--ink-3);
  }

  .btn-text {
    padding: 6px 2px;
    color: var(--ink-2);
    background: transparent;
    font-size: 0.85rem;
    text-decoration: underline;
    text-decoration-color: var(--line-2);
    text-underline-offset: 4px;
  }

  .btn-text:hover:not(:disabled) {
    color: var(--ink);
  }

  .btn-link {
    padding: 0;
    border-radius: 0;
    color: var(--ink-2);
    background: transparent;
    font-size: 0.75rem;
    text-decoration: underline;
    text-decoration-color: var(--line-2);
    text-underline-offset: 3px;
  }

  .btn-link:hover {
    color: var(--ink);
  }

  .btn-ghost {
    border: 1px solid var(--line-2);
    padding: 11px 18px;
    color: var(--ink-2);
    background: transparent;
    font-size: 0.9rem;
    font-weight: 500;
  }

  .btn-ghost:hover:not(:disabled) {
    border-color: var(--ink-3);
    color: var(--ink);
  }

  .parked-toggle {
    flex: 0 0 auto;
    padding: 4px var(--s1);
    font-size: 0.75rem;
    white-space: nowrap;
  }

  .parked-drawer {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
    border-left: 1px solid var(--line-2);
    padding-left: var(--s3);
  }

  .parked-drawer-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s3);
  }

  .parked-list {
    display: flex;
    flex-direction: column;
    gap: var(--s1);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .parked-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s2);
    border-bottom: 1px solid var(--line);
    padding: 4px 0;
  }

  .parked-item:last-child {
    border-bottom: 0;
  }

  .parked-text {
    color: var(--ink-2);
    font-size: 0.85rem;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }

  .focus-controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--s2) var(--s4);
    border-top: 1px solid var(--line);
    padding-top: var(--s3);
  }

  .goal-stepper,
  .stepper-controls,
  .whisper-controls {
    display: inline-flex;
    align-items: center;
    gap: var(--s2);
  }

  .control-label {
    color: var(--ink-3);
    font-size: 0.75rem;
  }

  .stepper-btn {
    display: grid;
    width: 28px;
    height: 28px;
    place-items: center;
    border: 1px solid var(--line-2);
    border-radius: var(--r-control);
    padding: 0;
    color: var(--ink-2);
    background: transparent;
    font-size: 0.9rem;
    line-height: 1;
  }

  .stepper-btn:hover:not(:disabled) {
    border-color: var(--ink-3);
    color: var(--ink);
  }

  .stepper-value {
    min-width: 7ch;
    color: var(--ink-2);
    font-size: 0.78rem;
    text-align: center;
  }

  .whisper-controls {
    gap: var(--s3);
  }

  .whisper-toggle {
    display: inline-flex;
    min-height: 30px;
    align-items: center;
    gap: var(--s2);
    color: var(--ink-2);
    font-size: 0.78rem;
    font-weight: 500;
    cursor: pointer;
  }

  .whisper-toggle input {
    appearance: none;
    display: grid;
    width: 16px;
    height: 16px;
    flex: 0 0 auto;
    place-content: center;
    margin: 0;
    border: 1px solid var(--line-2);
    border-radius: 3px;
    color: var(--bg);
    background: #0c130f;
    cursor: pointer;
  }

  .whisper-toggle input::before {
    width: 8px;
    height: 4px;
    border-bottom: 2px solid currentColor;
    border-left: 2px solid currentColor;
    content: "";
    transform: translateY(-1px) rotate(-45deg) scale(0);
  }

  .whisper-toggle input:checked {
    border-color: var(--ink-2);
    background: var(--ink);
  }

  .whisper-toggle input:checked::before {
    transform: translateY(-1px) rotate(-45deg) scale(1);
  }

  .whisper-toggle input:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .snooze-btn {
    font-size: 0.78rem;
  }

  .focus-unavailable {
    display: flex;
    max-width: 65ch;
    flex-direction: column;
    gap: var(--s1);
    padding: var(--s2) 0;
  }

  .focus-unavailable .t-label {
    color: var(--ink);
  }

  .recovery-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s2);
    margin-top: var(--s1);
  }

  .refresh-warning {
    max-width: 72ch;
    border-left: 2px solid var(--warn);
    padding-left: var(--s2);
    color: var(--warn);
  }

  .is-error {
    color: #ffc4c4;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
    clip-path: inset(50%);
    white-space: nowrap;
  }

  @media (prefers-reduced-motion: reduce) {
    .horizon-fill {
      transition: none;
    }
  }
</style>
