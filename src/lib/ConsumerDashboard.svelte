<!-- src/lib/ConsumerDashboard.svelte -->

<script lang="ts">
  import type { StartAtLoginState } from "$lib/start-at-login";
  import {
    describeRhythm,
    focusProgress,
    formatSyncPreview,
    startSyncPreviewClock,
    syncPreviewWorkMinutes,
    type ConsumerReminderPresentation,
    type ConsumerWarning
  } from "$lib/consumer-dashboard";
  import { gridPreview } from "$lib/break-grid";
  import { DASHBOARD_REMINDER_ACTIONS_LABEL } from "$lib/dashboard-a11y";
  import {
    MAX_BREAK_SECONDS,
    MAX_WORK_MINUTES,
    MIN_BREAK_SECONDS,
    MIN_WORK_MINUTES,
    reminderSettingsRecovery,
    type ReminderSettings,
    type ReminderSettingsErrorContext,
    type ReminderSettingsValidation
  } from "$lib/reminder-settings";
  import {
    reminderCapabilityAvailable,
    reminderPreviewLabel,
    type ReminderActionCommand,
    type ReminderStatus
  } from "$lib/reminder-status";
  import { dayStartOptions } from "$lib/day-start";
  import {
    storageUnavailable,
    storageUnavailableCopy,
    type StorageLoadHealth
  } from "$lib/storage-health";
  import {
    breakOutcomeStats,
    breakRefreshCaption,
    isBreakDayEmpty,
    weekBreakCaption,
    type BreakSummary
  } from "$lib/break-summary";
  import type { RefreshState } from "$lib/refresh-state";
  import { reflectionRecoveryFeedback } from "$lib/reflection-resource";
  import {
    activityFootnote,
    activityStatusCaption,
    formatActivityDuration,
    isActivityWindowEmpty,
    isActivityWindowStarting,
    todayErrorCaption,
    todayLoadingCaption,
    todayStaleCaption,
    type TodayActivity
  } from "$lib/today-activity";

  import {
    focusSwitchRefreshCaption,
    formatAverageSwitchCadence,
    weekFocusSwitchCaption,
    type FocusSwitchSummary
  } from "$lib/focus-switches";
  import ActivityStrip from "./ActivityStrip.svelte";
  import { activityWindowLabel } from "./activity-strip";

  type SettingsResult = "saved" | "reset" | null;
  let dayBoundaryExpanded = $state(false);

  type Props = {
    startup: StartAtLoginState;
    onStartupChange: (enabled: boolean) => void;
    onStartupRetry: () => void;
    visible?: boolean;
    presentation: ConsumerReminderPresentation;
    warning: ConsumerWarning | null;
    reminderStatus: ReminderStatus | null;
    reminderStatusError: string | null;
    reminderActionPending: ReminderActionCommand | null;
    reminderActionResult: string | null;
    overlayRunning: boolean;
    diagnosticsReady: boolean;
    activityRefresh: RefreshState<TodayActivity>;
    activityStorageHealth: StorageLoadHealth | null;
    activityRecoveryPending: "retry" | "startNew" | null;
    activityRecoveryError: "operation" | "followUp" | null;
    breakRefresh: RefreshState<BreakSummary>;
    breakStorageHealth: StorageLoadHealth | null;
    breakRecoveryPending: "retry" | "startNew" | null;
    breakRecoveryError: "operation" | "followUp" | null;
    focusSwitchRefresh: RefreshState<FocusSwitchSummary>;
    focusSwitchStorageHealth: StorageLoadHealth | null;
    focusSwitchRecoveryPending: "retry" | "startNew" | null;
    focusSwitchRecoveryError: "operation" | "followUp" | null;
    dayStartHour: number;
    savedSettings: ReminderSettings | null;
    settingsStorageHealth: StorageLoadHealth | null;
    settingsRecoveryPending: "retry" | "reset" | null;
    settingsOperationPending: "retry" | "save" | "reset" | null;
    settingsRecoveryError: boolean;
    timingEditorExpanded: boolean;
    workMinutesInput: string;
    breakSecondsInput: string;
    syncAcrossDevices: boolean;
    gridOffsetMinutes: number;
    preBreakCueEnabled: boolean;
    preBreakCueAvailable: boolean;
    settingsLoading: boolean;
    settingsSaving: boolean;
    settingsValidation: ReminderSettingsValidation;
    workMinutesError: string | null;
    breakSecondsError: string | null;
    settingsError: string | null;
    settingsErrorContext: ReminderSettingsErrorContext;
    settingsResult: SettingsResult;
    onTakeBreak: () => void;
    onPauseAction: () => void;
    onPreview: () => void;
    operatingSystem?: string | null;
    onToggleTimingEditor: () => void;
    onWorkMinutesInput: (value: string) => void;
    onBreakSecondsInput: (value: string) => void;
    onToggleSync: (enabled: boolean) => void;
    onTogglePreBreakCue: (enabled: boolean) => void;
    onSaveSettings: () => void;
    onResetSettings: () => void;
    onRetrySettings: () => void;
    onOpenDeveloperMode: () => void;
    onDayStartChange: (hour: number) => void;
    authorWebsiteError: boolean;
    onOpenAuthorWebsite: () => void;
    onViewHistory: (event: MouseEvent) => void;
    onRetryActivity: () => void;
    onStartNewActivity: () => void;
    onRetryBreakHistory: () => void;
    onStartNewBreakHistory: () => void;
    onRetryFocusSwitchHistory: () => void;
    onStartNewFocusSwitchHistory: () => void;
  };

  let {
    startup,
    onStartupChange,
    onStartupRetry,
    visible = true,
    presentation,
    warning,
    reminderStatus,
    reminderStatusError,
    reminderActionPending,
    reminderActionResult,
    overlayRunning,
    diagnosticsReady,
    activityRefresh,
    activityStorageHealth,
    activityRecoveryPending,
    activityRecoveryError,
    breakRefresh,
    breakStorageHealth,
    breakRecoveryPending,
    breakRecoveryError,
    focusSwitchRefresh,
    focusSwitchStorageHealth,
    focusSwitchRecoveryPending,
    focusSwitchRecoveryError,
    dayStartHour,
    savedSettings,
    settingsStorageHealth,
    settingsRecoveryPending,
    settingsOperationPending,
    settingsRecoveryError,
    timingEditorExpanded,
    workMinutesInput,
    breakSecondsInput,
    syncAcrossDevices,
    gridOffsetMinutes,
    preBreakCueEnabled,
    preBreakCueAvailable,
    settingsLoading,
    settingsSaving,
    settingsValidation,
    workMinutesError,
    breakSecondsError,
    settingsError,
    settingsErrorContext,
    settingsResult,
    onTakeBreak,
    onPauseAction,
    onPreview,
    operatingSystem = null,
    onToggleTimingEditor,
    onWorkMinutesInput,
    onBreakSecondsInput,
    onToggleSync,
    onTogglePreBreakCue,
    onSaveSettings,
    onResetSettings,
    onRetrySettings,
    onOpenDeveloperMode,
    onDayStartChange,
    authorWebsiteError,
    onOpenAuthorWebsite,
    onViewHistory,
    onRetryActivity,
    onStartNewActivity,
    onRetryBreakHistory,
    onStartNewBreakHistory,
    onRetryFocusSwitchHistory,
    onStartNewFocusSwitchHistory
  }: Props = $props();

  const focusSwitchSummary = $derived(
    focusSwitchRefresh.status === "fresh" || focusSwitchRefresh.status === "stale"
      ? focusSwitchRefresh.data
      : null
  );
  const focusSwitchStorageUnavailable = $derived(
    focusSwitchStorageHealth?.status === "unavailable"
  );
  const focusSwitchCadence = $derived(
    focusSwitchSummary &&
      (activityRefresh.status === "fresh" || activityRefresh.status === "stale")
      ? formatAverageSwitchCadence(
          focusSwitchSummary.lastDaySwitches,
          activityRefresh.data.activeSeconds
        )
      : null
  );
  const focusSwitchWeekLine = $derived(
    focusSwitchSummary ? weekFocusSwitchCaption(focusSwitchSummary) : ""
  );
  const focusSwitchCaptionText = $derived(focusSwitchRefreshCaption(focusSwitchRefresh));
  const focusSwitchRecoveryFeedback = $derived(
    focusSwitchRecoveryError === "operation"
      ? "Could not update local focus-switch history. The break timer is unaffected."
      : focusSwitchRecoveryError === "followUp"
        ? "Focus-switch history was updated, but its current state could not be refreshed."
        : null
  );
  const progress = $derived(focusProgress(reminderStatus, savedSettings));
  const pauseLabel = $derived(
    reminderActionPending === "pause_reminders"
      ? "Pausing…"
      : reminderActionPending === "resume_reminders"
        ? "Resuming…"
        : (reminderStatus?.pauseActionLabel ?? "Pause for 30 minutes")
  );
  const settingsRecovery = $derived(
    reminderSettingsRecovery(settingsStorageHealth, savedSettings, settingsLoading)
  );
  const pauseActionAvailable = $derived(
    reminderCapabilityAvailable(
      reminderStatus,
      reminderStatusError,
      settingsStorageHealth,
      "pauseActionEnabled"
    )
  );
  const takeBreakAvailable = $derived(
    reminderCapabilityAvailable(
      reminderStatus,
      reminderStatusError,
      settingsStorageHealth,
      "takeBreakEnabled"
    )
  );
  const previewAvailable = $derived(
    reminderCapabilityAvailable(
      reminderStatus,
      reminderStatusError,
      settingsStorageHealth,
      "previewEnabled"
    )
  );
  const previewDisabled = $derived(
    overlayRunning || !diagnosticsReady || !previewAvailable
  );
  const previewLabel = $derived(reminderPreviewLabel(reminderStatus, overlayRunning));
  const rhythm = $derived(
    savedSettings
      ? describeRhythm(savedSettings)
      : settingsRecovery.unavailable
        ? settingsRecovery.heading
        : "Reading saved rhythm…"
  );
  const timeFormat = new Intl.DateTimeFormat([], { hour: "numeric", minute: "2-digit" });

  // The "upcoming" branch of the sync preview renders absolute times, so it
  // goes stale the instant it is computed unless something re-triggers the
  // derivation as the clock moves. Date.now() alone carries no reactivity —
  // $derived.by only reruns when a tracked value it reads changes — so this
  // state exists purely to give the derivation a value to track. The
  // interval only runs while the preview is actually on screen.
  let previewNowMs = $state(Date.now());

  $effect(() => {
    if (!(timingEditorExpanded && syncAcrossDevices)) return;
    return startSyncPreviewClock(
      (nowMs) => {
        previewNowMs = nowMs;
      },
      Date.now,
      (refresh, intervalMs) => {
        const interval = window.setInterval(refresh, intervalMs);
        return () => window.clearInterval(interval);
      }
    );
  });

  const syncPreview = $derived.by(() => {
    if (!savedSettings) return "";
    const workMinutes = syncPreviewWorkMinutes(
      settingsValidation.settings?.workMinutes,
      savedSettings.workMinutes
    );
    const preview = gridPreview(previewNowMs, workMinutes, gridOffsetMinutes);
    return formatSyncPreview(preview, gridOffsetMinutes, timeFormat);
  });
  const settingsConfirmation = $derived(
    settingsResult === "saved"
      ? "Settings saved."
      : settingsResult === "reset"
        ? "Default settings restored."
        : null
  );
  const hasReminderActions = $derived(
    presentation.showTakeBreak ||
      presentation.showPause ||
      presentation.showResume ||
      reminderActionResult !== null
  );
  const activityStorageUnavailable = $derived(
    storageUnavailable(activityStorageHealth)
  );
  const activityRecoveryFeedback = $derived(
    reflectionRecoveryFeedback("activity", activityRecoveryError)
  );
  const breakRecoveryFeedback = $derived(
    reflectionRecoveryFeedback("break", breakRecoveryError)
  );
  const breakStorageUnavailable = $derived(storageUnavailable(breakStorageHealth));
  const activityUnavailableCopy = storageUnavailableCopy("activity");
  const breakUnavailableCopy = storageUnavailableCopy("breaks");
  const todayActivity = $derived(activityRefresh.data);
  const breakSummary = $derived(breakRefresh.data);
  const activityKind = $derived(
    activityStatusCaption(todayActivity, activityRefresh.status)
  );
  const activityEndMs = $derived(activityRefresh.asOfMs ?? 0);
  const activityRange = $derived(todayActivity && activityEndMs
    ? activityWindowLabel(todayActivity.windowSeconds, activityEndMs) : "");
  const activityEmpty = $derived(
    todayActivity ? isActivityWindowEmpty(todayActivity) : false
  );
  const activityPending = $derived(todayActivity?.probeStatus === "pending");
  const activityStarting = $derived(
    todayActivity ? isActivityWindowStarting(todayActivity) : false
  );
  const breakStats = $derived(breakSummary ? breakOutcomeStats(breakSummary) : []);
  const breakDayEmpty = $derived(breakSummary ? isBreakDayEmpty(breakSummary) : false);
  const breakCaption = $derived(breakRefreshCaption(breakRefresh));
  const weekCaption = $derived.by(() => {
    if (!breakSummary) return "";
    const caption = weekBreakCaption(breakSummary);
    if (!caption || breakRefresh.status !== "stale") return caption;
    return `Last known: ${caption}`;
  });
</script>

<main class="wrap">
  <header class="top">
    <span class="wordmark-crop">
    <img
      class="consumer-wordmark"
      src="/unfocus-wordmark-mist.svg"
      width="160"
      height="43"
      alt="Unfocus"
      draggable="false"
    />
    </span>
  </header>

  <section class="state" aria-labelledby="consumer-state-title">
    <div class="state-copy" aria-live="polite" aria-atomic="true">
      <h1
        id="consumer-state-title"
        class="t-display"
        data-type-role="reflective-display"
      >
        {presentation.heading}
      </h1>
      <div class="meter">
        <p class="t-lead">{presentation.secondary}</p>
        {#if progress !== null}
          <div class="progress" aria-hidden="true">
            <i style={`width: ${Math.round(progress * 100)}%`}></i>
          </div>
        {/if}
      </div>
    </div>

    {#if hasReminderActions}
      <section class="cta" aria-label={DASHBOARD_REMINDER_ACTIONS_LABEL}>
        {#if presentation.showTakeBreak}
          <button
            class="btn-primary"
            type="button"
            onclick={onTakeBreak}
            disabled={!takeBreakAvailable || reminderActionPending !== null || settingsOperationPending !== null}
          >
            {reminderActionPending === "take_break_now" ? "Starting…" : "Take a break"}
          </button>
        {/if}
        {#if presentation.showPause || presentation.showResume}
          <button
            class={presentation.showResume ? "btn-primary" : "btn-ghost"}
            type="button"
            onclick={onPauseAction}
            disabled={!pauseActionAvailable || reminderActionPending !== null || settingsOperationPending !== null}
          >
            {pauseLabel}
          </button>
        {/if}
        <div class="action-feedback t-micro" aria-live="polite">
          {reminderActionResult ?? ""}
        </div>
      </section>
    {/if}
  </section>

  {#if warning}
    <section class="warn" role="status" aria-labelledby="warning-title">
      <h2 id="warning-title" class="t-label">{warning.heading}</h2>
      <p class="t-micro">{warning.message}</p>
      <button class="btn-text" type="button" onclick={onOpenDeveloperMode}>
        View details
      </button>
    </section>
  {/if}

  <section class="rhythm" aria-labelledby="rhythm-title">
    <div>
      <h2 id="rhythm-title" class="t-label">Your rhythm</h2>
      <p class="t-micro">{rhythm}</p>
    </div>
    <div class="rhythm-actions">
      <button
        id="timing-editor-trigger"
        class="btn-text"
        type="button"
        aria-label={timingEditorExpanded ? "Close timing editor" : "Edit timing"}
        aria-expanded={timingEditorExpanded}
        aria-controls="timing-editor"
        onclick={onToggleTimingEditor}
        disabled={settingsLoading || settingsRecovery.unavailable}
      >
        {timingEditorExpanded ? "Close" : "Edit timing"}
      </button>
      {#if operatingSystem !== null && operatingSystem !== "macos"}
        <button class="btn-text" type="button" onclick={onPreview} disabled={previewDisabled}>
          {previewLabel}
        </button>
      {/if}
    </div>

    {#if settingsRecovery.unavailable}
      <div class="settings-recovery" role="status">
        <p class="t-label">{settingsRecovery.heading}</p>
        <p class="t-micro">{settingsRecovery.message}</p>
        <div class="settings-actions">
          {#if settingsRecovery.canRetry}
            <button
              class="btn-ghost"
              type="button"
              onclick={onRetrySettings}
              disabled={settingsOperationPending !== null || reminderActionPending !== null}
            >
              {settingsRecoveryPending === "retry" ? "Retrying…" : "Retry"}
            </button>
          {/if}
          {#if settingsRecovery.canRestoreDefaults}
            <button
              class="btn-ghost"
              type="button"
              onclick={onResetSettings}
              disabled={settingsOperationPending !== null || reminderActionPending !== null}
            >
              {settingsRecoveryPending === "reset"
                ? "Restoring…"
                : "Preserve unreadable settings and restore defaults"}
            </button>
          {/if}
        </div>
        {#if settingsRecoveryError}
          <p class="t-micro form-error">
            {settingsErrorContext === "saveUnconfirmed"
              ? "We couldn’t confirm whether the requested timing was saved. Saved timing is still unavailable."
              : "Saved timing is still unavailable. You can try again."}
          </p>
        {/if}
      </div>
    {:else if timingEditorExpanded}
      <div id="timing-editor" class="timing-editor">
        <form
          novalidate
          aria-busy={settingsSaving}
          aria-describedby="timing-editor-intro"
          onsubmit={(event) => {
            event.preventDefault();
            onSaveSettings();
          }}
        >
          <p id="timing-editor-intro" class="t-micro timing-editor-intro">
            Changes take effect after you save.
          </p>

          <div class="duration-fields">
            <div class="duration-field">
              <label for="consumer-work-duration">Focus duration</label>
              <div class="duration-input" class:invalid={workMinutesError}>
                <input
                  id="consumer-work-duration"
                  data-type-role="mono"
                  type="text"
                  inputmode="numeric"
                  pattern="[0-9]*"
                  autocomplete="off"
                  value={workMinutesInput}
                  disabled={settingsLoading || settingsSaving}
                  aria-invalid={workMinutesError ? "true" : "false"}
                  aria-describedby={workMinutesError
                    ? "consumer-work-help consumer-work-error"
                    : "consumer-work-help"}
                  oninput={(event) =>
                    onWorkMinutesInput((event.currentTarget as HTMLInputElement).value)}
                />
                <span>minutes</span>
              </div>
              <small id="consumer-work-help">{MIN_WORK_MINUTES}–{MAX_WORK_MINUTES} whole minutes</small>
              {#if workMinutesError}
                <small id="consumer-work-error" class="field-error">{workMinutesError}</small>
              {/if}
            </div>

            <div class="duration-field">
              <label for="consumer-break-duration">Rest duration</label>
              <div class="duration-input" class:invalid={breakSecondsError}>
                <input
                  id="consumer-break-duration"
                  data-type-role="mono"
                  type="text"
                  inputmode="numeric"
                  pattern="[0-9]*"
                  autocomplete="off"
                  value={breakSecondsInput}
                  disabled={settingsLoading || settingsSaving}
                  aria-invalid={breakSecondsError ? "true" : "false"}
                  aria-describedby={breakSecondsError
                    ? "consumer-break-help consumer-break-error"
                    : "consumer-break-help"}
                  oninput={(event) =>
                    onBreakSecondsInput((event.currentTarget as HTMLInputElement).value)}
                />
                <span>seconds</span>
              </div>
              <small id="consumer-break-help">{MIN_BREAK_SECONDS}–{MAX_BREAK_SECONDS} whole seconds</small>
              {#if breakSecondsError}
                <small id="consumer-break-error" class="field-error">{breakSecondsError}</small>
              {/if}
            </div>
          </div>

          {#if preBreakCueAvailable}
            <div class="setting-field">
              <label class="setting-toggle">
                <input
                  type="checkbox"
                  checked={preBreakCueEnabled}
                  aria-describedby="consumer-cue-help"
                  onchange={(event) => onTogglePreBreakCue(event.currentTarget.checked)}
                  disabled={settingsLoading || settingsSaving}
                />
                Pre-break heads-up
              </label>
              <p id="consumer-cue-help" class="t-micro">
                Briefly appears one minute before a scheduled break, then returns for the
                final ten seconds. It never takes focus.
              </p>
            </div>
          {/if}

          <div class="setting-field">
            <label class="setting-toggle">
              <input
                type="checkbox"
                checked={syncAcrossDevices}
                aria-describedby={syncAcrossDevices
                  ? "consumer-sync-help consumer-sync-preview"
                  : "consumer-sync-help"}
                onchange={(event) => onToggleSync(event.currentTarget.checked)}
                disabled={settingsLoading || settingsSaving}
              />
              Sync breaks across devices
            </label>
            <p id="consumer-sync-help" class="t-micro">
              Breaks land on the clock instead of counting from when you started, so every
              device with the same settings rests together. Nothing is sent over the network.
            </p>
            {#if syncAcrossDevices}
              <p
                id="consumer-sync-preview"
                class="t-micro sync-preview"
                data-type-role="mono"
              >
                This device · {syncPreview}
              </p>
            {/if}
          </div>

          <div class="settings-actions">
            <button
              class="btn-primary"
              type="submit"
              disabled={settingsLoading || settingsSaving || reminderActionPending !== null || !settingsValidation.settings}
            >
              {settingsOperationPending === "save" ? "Saving…" : "Save settings"}
            </button>
            <button
              class="btn-ghost"
              type="button"
              onclick={onResetSettings}
              disabled={settingsLoading || settingsSaving || reminderActionPending !== null}
            >
              {settingsOperationPending === "reset" ? "Resetting…" : "Reset to defaults"}
            </button>
          </div>

          {#if settingsError}
            <p class="form-error" role="alert">
              {settingsErrorContext === "load"
                ? "We couldn’t load your saved timing."
                : settingsErrorContext === "reset"
                  ? "We couldn’t restore the default timing. Your previous rhythm was retained."
                  : settingsErrorContext === "saveReloaded"
                    ? "We couldn’t confirm the requested timing, so we reloaded the current saved timing."
                    : settingsErrorContext === "saveUnconfirmed"
                      ? "We couldn’t confirm whether this timing was saved. Retry loading saved timing."
                      : "We couldn’t save this timing. Try again after reviewing the current saved timing."}
            </p>
          {/if}
        </form>

        <details class="advanced">
          <summary>Advanced</summary>
          <p>Review technical health details and native probe controls.</p>
          <button class="btn-ghost" type="button" onclick={onOpenDeveloperMode}>
            Open developer mode
          </button>
        </details>
      </div>
    {/if}
    {#if startup.status?.supported || startup.error}
      <div class="setting-field">
        <label class="setting-toggle">
          <input
            type="checkbox"
            checked={startup.status?.enabled ?? false}
            disabled={startup.pending || startup.status === null}
            aria-describedby="startup-setting-description"
            onchange={(event) => {
              const enabled = event.currentTarget.checked;
              event.currentTarget.checked = startup.status?.enabled ?? false;
              onStartupChange(enabled);
            }}
          />
          Start at login
        </label>
        <p id="startup-setting-description" class="t-micro">
          Start reminders quietly in the tray after you log in. Saved immediately.
        </p>
        {#if startup.pending}
          <p class="t-micro" role="status">Updating startup setting…</p>
        {/if}
        {#if startup.error}
          <p class="t-micro form-error" role="alert">Could not confirm start at login: {startup.error}</p>
          <button class="btn-ghost" type="button" onclick={onStartupRetry} disabled={startup.pending}>
            Retry reading startup setting
          </button>
        {/if}
      </div>
    {/if}
    <div class="settings-confirmation t-micro" aria-live="polite">
      {settingsConfirmation ?? ""}
    </div>
  </section>

  <hr class="rule" />

  <section class="section" aria-labelledby="today-title">
    <div class="section-head">
      <h2 id="today-title" class="t-title">Your day</h2>
      <button
        id="view-history-trigger"
        class="btn-text"
        type="button"
        onclick={onViewHistory}
        disabled={activityStorageUnavailable || breakStorageUnavailable}
      >
        View history
      </button>
    </div>
    <div class="section-context">
      <div class="period-context">
        <p class="t-micro">{todayActivity?.windowLabel ?? "Last 24 hours"} · {activityKind}</p>
        {#if activityRange}<p class="t-micro range-label">{activityRange}{activityRefresh.status === "stale" ? " · Last known" : ""}</p>{/if}
      </div>
      <button type="button" class="btn-link day-boundary-toggle"
        aria-expanded={dayBoundaryExpanded} aria-controls="day-boundary-settings"
        onclick={() => (dayBoundaryExpanded = !dayBoundaryExpanded)}>Day boundary</button>
      <div id="day-boundary-settings" class="display-settings" hidden={!dayBoundaryExpanded}>
        <p class="t-micro">Marks the start of your day on this rolling chart and groups days in History. These totals always cover the last 24 hours.</p>
        <label class="day-start t-micro">
          Day starts
          <select
            class="day-start-select"
            data-type-role="mono"
            value={dayStartHour}
            onchange={(event) => onDayStartChange(Number(event.currentTarget.value))}
          >
            {#each dayStartOptions() as option (option.hour)}
              <option value={option.hour}>{option.label}</option>
            {/each}
          </select>
        </label>
      </div>
    </div>

    {#if activityRecoveryFeedback}
      <p class="t-micro is-error" role="status">{activityRecoveryFeedback}</p>
    {/if}

    {#if activityStorageUnavailable}
      <div class="history-unavailable" role="status">
        <p class="t-label">{activityUnavailableCopy.heading}</p>
        <p class="t-micro">{activityUnavailableCopy.message}</p>
        <div class="recovery-actions">
          <button
            class="btn-ghost"
            type="button"
            onclick={onRetryActivity}
            disabled={activityRecoveryPending !== null}
          >
            {activityRecoveryPending === "retry" ? "Retrying…" : "Retry"}
          </button>
          {#if activityStorageHealth?.recovery === "retryOrStartNew"}
            <button
              class="btn-ghost"
              type="button"
              onclick={onStartNewActivity}
              disabled={activityRecoveryPending !== null}
            >
              {activityRecoveryPending === "startNew"
                ? "Starting…"
                : "Preserve unreadable file and start new history"}
            </button>
          {/if}
        </div>
      </div>
    {:else if todayActivity}
      {#if activityRefresh.status === "stale"}
        <p class="t-micro refresh-warning" role="status">
          {todayStaleCaption(activityRefresh.error)}
        </p>
      {/if}
      {#if activityRefresh.status !== "stale" && activityPending}
        <div class="activity-starting" role="status">
          <p class="t-label">Checking presence</p>
          <p class="t-micro">
            Waiting for the first local keyboard or mouse presence sample.
          </p>
        </div>
        <p class="t-micro activity-note">
          Keyboard and mouse presence only · nothing is keylogged
        </p>
      {:else if activityRefresh.status !== "stale" && activityStarting}
        <div class="activity-starting" role="status">
          <p class="t-label">Building your day</p>
          <p class="t-micro">
            Your first activity summary appears after one minute of local presence samples.
          </p>
        </div>
        <p class="t-micro activity-note">
          Keyboard and mouse presence only · nothing is keylogged
        </p>
      {:else}
        <div
          class="stats activity-stats"
          role="group"
          aria-label={activityRefresh.status === "stale"
            ? "Last-known activity totals for the rolling window"
            : "Activity totals for the rolling window"}
        >
          <div class="stat" class:is-zero={todayActivity.activeSeconds <= 0}>
            <span class="num">{formatActivityDuration(todayActivity.activeSeconds)}</span>
            <span class="t-micro">Active</span>
          </div>
          <div class="stat" class:is-zero={todayActivity.afkSeconds <= 0}>
            <span class="num">{formatActivityDuration(todayActivity.afkSeconds)}</span>
            <span class="t-micro">Away</span>
          </div>
          <div class="stat" class:is-zero={todayActivity.longestActiveSeconds <= 0}>
            <span class="num">{formatActivityDuration(todayActivity.longestActiveSeconds)}</span>
            <span class="t-micro">Longest activity stretch</span>
          </div>
          <div
            class="stat"
            class:is-zero={!focusSwitchSummary || focusSwitchSummary.lastDaySwitches <= 0}
            title={focusSwitchCaptionText}
          >
            <span class="num">
              {focusSwitchSummary ? focusSwitchSummary.lastDaySwitches : "—"}
            </span>
            <span class="t-micro">
              Focus switches{focusSwitchCadence ? ` · ${focusSwitchCadence}` : ""}
            </span>
          </div>
        </div>

        <p class="t-micro stretch-note">
          {todayActivity.deepBlockCount} activity {todayActivity.deepBlockCount === 1 ? "stretch" : "stretches"} of {formatActivityDuration(todayActivity.deepBlockMinSeconds)} or more.{focusSwitchWeekLine ? ` ${focusSwitchWeekLine}` : ""}
        </p>
        <ActivityStrip activity={todayActivity} endMs={activityEndMs} {dayStartHour}
          stale={activityRefresh.status === "stale"} {visible} {breakRefresh} {focusSwitchRefresh} />

        {#if activityRefresh.status === "fresh" && activityEmpty}
          <p class="t-micro" role="status">
            No active or away time classified in this window yet.
          </p>
        {/if}
        <p class="t-micro activity-note">
          {activityFootnote(todayActivity.afkThresholdSeconds)} · {focusSwitchCaptionText}
        </p>
      {/if}
    {:else if activityRefresh.status === "unavailable"}
      <p class="t-micro is-error" role="status">
        {todayErrorCaption(activityRefresh.error)}
      </p>
    {:else}
      <p class="t-micro" role="status">{todayLoadingCaption()}</p>
    {/if}

    {#if focusSwitchRecoveryFeedback}
      <p class="t-micro is-error" role="status">{focusSwitchRecoveryFeedback}</p>
    {/if}

    {#if focusSwitchStorageUnavailable}
      <div class="history-unavailable" role="status">
        <p class="t-label">Focus-switch history unavailable</p>
        <p class="t-micro">
          Unfocus could not read local focus-switch history. The break timer is unaffected.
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
              {focusSwitchRecoveryPending === "startNew" ? "Starting new…" : "Start new"}
            </button>
          {/if}
        </div>
      </div>
    {:else if focusSwitchRefresh.status === "unavailable"}
      <p class="t-micro is-error" role="status">{focusSwitchCaptionText}</p>
    {/if}
  </section>

  <hr class="rule" />

  <section class="section" aria-labelledby="break-history-title">
    <div class="section-head">
      <h2 id="break-history-title" class="t-title">Breaks</h2>
      {#if breakSummary}
        <p class="t-micro">
          {breakSummary.windowLabel}{breakRefresh.status === "stale" ? " · Last known" : ""}
        </p>
      {/if}
    </div>

    {#if breakRecoveryFeedback}
      <p class="t-micro is-error" role="status">{breakRecoveryFeedback}</p>
    {/if}

    {#if breakStorageUnavailable}
      <div class="history-unavailable" role="status">
        <p class="t-label">{breakUnavailableCopy.heading}</p>
        <p class="t-micro">{breakUnavailableCopy.message}</p>
        <div class="recovery-actions">
          <button
            class="btn-ghost"
            type="button"
            onclick={onRetryBreakHistory}
            disabled={breakRecoveryPending !== null}
          >
            {breakRecoveryPending === "retry" ? "Retrying…" : "Retry"}
          </button>
          {#if breakStorageHealth?.recovery === "retryOrStartNew"}
            <button
              class="btn-ghost"
              type="button"
              onclick={onStartNewBreakHistory}
              disabled={breakRecoveryPending !== null}
            >
              {breakRecoveryPending === "startNew"
                ? "Starting…"
                : "Preserve unreadable file and start new break history"}
            </button>
          {/if}
        </div>
      </div>
    {:else if breakSummary}
      <div
        class="stats"
        class:is-empty={breakDayEmpty}
        role="group"
        aria-label={breakRefresh.status === "stale"
          ? "Last-known break outcome counts for the last day"
          : "Break outcome counts for the last day"}
      >
        {#each breakStats as stat (stat.kind)}
          <div class="stat" class:is-zero={stat.count <= 0} title={stat.hint}>
            <span class="num" aria-label={`${stat.count} ${stat.label.toLowerCase()}. ${stat.hint}`}
              >{stat.count}</span
            >
            <span class="t-micro">{stat.label}</span>
          </div>
        {/each}
      </div>
      <p
        class="t-micro"
        class:refresh-warning={breakRefresh.status === "stale"}
        role={breakRefresh.status === "stale" ? "status" : undefined}
      >
        {breakCaption}
      </p>
      {#if weekCaption}
        <p class="t-micro">{weekCaption}</p>
      {/if}
    {:else if breakRefresh.status === "unavailable"}
      <p class="t-micro is-error" role="status">{breakCaption}</p>
    {:else}
      <p class="t-micro" role="status">{breakCaption}</p>
    {/if}
  </section>

  <hr class="rule" />

  <footer class="credit">
    <p class="t-micro">
      © 2026 <button
        class="btn-link"
        type="button"
        aria-label="Abhik Sarkar, opens abhik.ai in your browser"
        onclick={onOpenAuthorWebsite}>Abhik Sarkar</button
      >
    </p>
    {#if authorWebsiteError}
      <p class="t-micro credit-error" role="alert">
        We couldn’t open your browser. The address is abhik.ai
      </p>
    {/if}
  </footer>
</main>

<style>
  .wrap {
    display: flex;
    width: min(100%, clamp(780px, 80vw, 1280px));
    min-height: 100vh;
    flex-direction: column;
    gap: var(--s4);
    margin: 0 auto;
    padding: var(--s5) var(--s6) var(--s6);
  }

  .top {
    display: flex;
    align-items: center;
  }

  .consumer-wordmark {
    display: block;
    width: 160px;
    max-width: none;
    margin-left: -18.819px;
    height: auto;
  }

  /* The SVG artwork spans x=141.144..1058.853 in a 1200-wide viewBox.
     Crop its side bearings at the existing 160px scale, retaining its height. */
  .wordmark-crop {
    display: block;
    width: 122.362px;
    overflow: hidden;
  }

  .rule {
    height: 1px;
    margin: 0;
    border: 0;
    background: var(--line);
  }

  .state,
  .state-copy {
    display: flex;
    flex-direction: column;
    gap: var(--s5);
  }

  .meter {
    display: flex;
    max-width: 46ch;
    flex-direction: column;
    gap: var(--s2);
  }

  .progress {
    overflow: hidden;
    height: 2px;
    border-radius: 2px;
    background: var(--line-2);
  }

  .progress i {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: var(--accent);
    transition: width 400ms linear;
  }

  .cta {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s2);
  }

  .action-feedback {
    width: 100%;
    color: var(--ink-2);
  }

  .action-feedback:empty {
    display: none;
  }

  .t-display {
    max-width: 20ch;
    margin: 0;
    font-size: clamp(2rem, 4.4vw, 2.9rem);
    font-weight: 450;
    letter-spacing: -0.006em;
    line-height: 1.1;
  }

  .t-lead {
    margin: 0;
    color: var(--ink-2);
    font-size: 1.02rem;
    line-height: 1.5;
  }

  .t-micro {
    margin: 0;
    color: var(--ink-3);
    font-size: 0.75rem;
    line-height: 1.45;
  }

  .t-label {
    margin: 0;
    color: var(--ink-2);
    font-size: 0.8rem;
    font-weight: 500;
  }

  button {
    border: 0;
    border-radius: var(--r-button);
    font: inherit;
    cursor: pointer;
  }

  button:focus-visible,
  summary:focus-visible {
    outline: 3px solid #d9efdf;
    outline-offset: 3px;
  }

  button:disabled {
    cursor: not-allowed;
    opacity: 0.52;
  }

  .btn-primary {
    padding: 11px 22px;
    color: var(--accent-ink);
    background: var(--accent);
    font-size: 0.9rem;
    font-weight: 600;
  }

  .btn-primary:hover:not(:disabled) {
    background: var(--accent-hover);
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

  .btn-primary:active:not(:disabled),
  .btn-ghost:active:not(:disabled) {
    transform: translateY(1px);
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
    font-size: inherit;
    text-decoration: underline;
    text-decoration-color: var(--line-2);
    text-underline-offset: 3px;
  }

  .btn-link:hover {
    color: var(--ink);
  }

  h1,
  h2,
  p {
    margin-top: 0;
  }

  .t-title {
    margin: 0;
    font-size: 1.3rem;
    font-weight: 500;
    letter-spacing: -0.01em;
    line-height: 1.25;
  }

  .num {
    color: var(--ink);
    font-size: clamp(1.625rem, 2vw, 1.75rem);
    line-height: 1.2;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    letter-spacing: -0.02em;
  }

  .section {
    display: flex;
    flex-direction: column;
    gap: var(--s3);
  }

  .section-head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--s1) var(--s4);
  }

  .stats {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    width: 100%;
    max-width: 50rem;
    gap: 2px var(--s6);
  }

  .activity-stats {
    grid-template-columns: repeat(4, minmax(0, 1fr));
    max-width: 50rem;
    margin-top: var(--s1);
  }

  .stat .t-micro { font-size: 0.8125rem; }

  .stats.is-empty {
    opacity: 0.72;
  }

  .stat {
    display: flex;
    min-width: 0;
    flex-direction: column;
    gap: 2px;
  }

  @supports (grid-template-rows: subgrid) {
    .stat {
      display: grid;
      grid-row: span 2;
      grid-template-rows: subgrid;
    }
  }

  .stat.is-zero .num {
    color: var(--ink-3);
    font-weight: 400;
  }

  .range-label, .stretch-note { color: var(--ink-2); }
  .period-context { display: flex; flex-direction: column; gap: var(--s1); }
  .period-context .t-micro { font-size: 0.8125rem; }
  .day-boundary-toggle { align-self: start; font-size: 0.8125rem; }
  .display-settings { grid-column: 1 / -1; padding: var(--s3) var(--s4); border-block: 1px solid var(--line); color: var(--ink-2); }
  .display-settings p { max-width: 72ch; margin-bottom: var(--s2); font-size: 0.8125rem; }
  .section-context {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: start;
    gap: var(--s2) var(--s4);
  }

  .day-start {
    display: inline-flex;
    min-height: 30px;
    align-items: center;
    gap: var(--s1);
    color: var(--ink-3);
  }

  .day-start-select {
    appearance: none;
    min-height: 30px;
    border: 1px solid var(--line);
    border-radius: var(--r-control);
    background: transparent;
    color: var(--ink-2);
    font: inherit;
    font-family: var(--mono);
    padding: 2px 22px 2px 8px;
    background-image: linear-gradient(45deg, transparent 50%, var(--ink-3) 50%),
      linear-gradient(135deg, var(--ink-3) 50%, transparent 50%);
    background-position: right 10px center, right 6px center;
    background-size: 4px 4px, 4px 4px;
    background-repeat: no-repeat;
  }

  .day-start-select:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .activity-starting,
  .history-unavailable {
    display: flex;
    max-width: 65ch;
    flex-direction: column;
    gap: var(--s1);
    padding: var(--s2) 0;
  }

  .activity-starting .t-label,
  .history-unavailable .t-label {
    color: var(--ink);
  }

  .recovery-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s2);
    margin-top: var(--s1);
  }

  .activity-note {
    max-width: 72ch;
  }

  .refresh-warning {
    max-width: 72ch;
    border-left: 2px solid var(--warn);
    padding-left: var(--s2);
    color: var(--warn);
  }

  .is-error,
  .duration-field .field-error,
  .form-error,
  .credit-error {
    color: #ffc4c4;
  }

  .rhythm {
    display: grid;
    align-items: baseline;
    gap: var(--s3) var(--s4);
    grid-template-columns: minmax(0, 1fr) auto;
  }

  .rhythm-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s4);
  }

  .warn {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--s1);
    border-left: 2px solid var(--warn);
    padding-left: var(--s3);
  }

  .warn .t-label {
    color: var(--warn);
  }

  .warn .t-micro {
    max-width: 65ch;
  }

  .timing-editor,
  .settings-recovery {
    grid-column: 1 / -1;
    border-top: 1px solid var(--line);
    padding-top: var(--s4);
  }

  .settings-recovery {
    display: flex;
    max-width: 65ch;
    flex-direction: column;
    gap: var(--s1);
  }

  .timing-editor-intro {
    max-width: 65ch;
    margin-bottom: var(--s3);
  }

  .duration-fields {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 14px;
  }

  .duration-field label {
    display: block;
    margin-bottom: 7px;
    color: var(--ink);
    font-size: 0.78rem;
    font-weight: 600;
  }

  .duration-input {
    display: flex;
    align-items: center;
    border: 1px solid var(--line-2);
    border-radius: var(--r-control);
    background: #0c130f;
  }

  .duration-input:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px rgba(127, 215, 154, 0.18);
  }

  .duration-input.invalid {
    border-color: #c16a6a;
  }

  .duration-input.invalid:focus-within {
    box-shadow: 0 0 0 3px rgba(193, 106, 106, 0.18);
  }

  .duration-input input {
    width: 100%;
    min-width: 0;
    border: 0;
    outline: 0;
    padding: 10px 5px 10px 12px;
    color: var(--ink);
    background: transparent;
    font: inherit;
    font-family: var(--mono);
  }

  .duration-input span {
    padding-right: 11px;
    color: var(--ink-2);
    font-size: 0.75rem;
  }

  .duration-field small {
    display: block;
    margin-top: 6px;
    color: var(--ink-2);
    font-size: 0.75rem;
  }

  .setting-field {
    margin-top: 15px;
    padding-top: 15px;
    border-top: 1px solid var(--line);
  }

  .setting-toggle {
    display: inline-flex;
    min-height: 40px;
    align-items: center;
    gap: var(--s2);
    padding: var(--s1) 0;
    color: var(--ink);
    font-size: 0.78rem;
    font-weight: 600;
    cursor: pointer;
  }

  .setting-toggle input {
    appearance: none;
    display: grid;
    width: 18px;
    height: 18px;
    flex: 0 0 auto;
    place-content: center;
    margin: 0;
    border: 1px solid var(--line-2);
    color: var(--bg);
    background: #0c130f;
    cursor: pointer;
  }

  .setting-toggle input::before {
    width: 9px;
    height: 5px;
    border-bottom: 2px solid currentColor;
    border-left: 2px solid currentColor;
    content: "";
    transform: translateY(-1px) rotate(-45deg) scale(0);
  }

  .setting-toggle input:checked {
    border-color: var(--ink-2);
    background: var(--ink);
  }

  .setting-toggle input:checked::before {
    transform: translateY(-1px) rotate(-45deg) scale(1);
  }

  .setting-toggle input:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .setting-toggle input:disabled {
    cursor: not-allowed;
    opacity: 0.52;
  }

  .setting-field .t-micro {
    max-width: 65ch;
    margin: 6px 0 0;
  }

  .sync-preview {
    border-left: 2px solid var(--line-2);
    padding-left: var(--s2);
    color: var(--ink-2);
  }

  .settings-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 15px;
  }

  .form-error {
    margin: 10px 0 0;
    font-size: 0.75rem;
  }

  .advanced {
    margin-top: 17px;
    border-top: 1px solid var(--line);
    padding-top: 14px;
    color: var(--ink-2);
  }

  .advanced summary {
    display: inline-flex;
    width: fit-content;
    min-height: 40px;
    align-items: center;
    cursor: pointer;
    color: var(--ink);
    font-size: 0.78rem;
    font-weight: 600;
  }

  .advanced summary::marker {
    content: "";
  }

  .advanced summary::-webkit-details-marker {
    display: none;
  }

  .advanced summary::after {
    width: 6px;
    height: 6px;
    margin-left: 10px;
    border-right: 1.5px solid currentColor;
    border-bottom: 1.5px solid currentColor;
    content: "";
    transform: translateY(-2px) rotate(45deg);
  }

  .advanced[open] summary::after {
    transform: translateY(2px) rotate(225deg);
  }

  .advanced p {
    max-width: 65ch;
    margin: 9px 0;
    font-size: 0.75rem;
  }

  .settings-confirmation {
    grid-column: 1 / -1;
    color: var(--ink-2);
  }

  .settings-confirmation:empty {
    display: none;
  }

  @media (max-width: 760px) {
    .wrap {
      padding: var(--s4) var(--s4) var(--s6);
    }

    .stats {
      gap: var(--s4) var(--s5);
    }

    .duration-fields {
      grid-template-columns: 1fr;
    }
  }

  .credit {
    display: flex;
    flex-direction: column;
    gap: var(--s1);
  }

  @media (max-width: 520px) {
    .rhythm {
      grid-template-columns: 1fr;
    }

    .stats {
      display: grid;
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  @media (prefers-contrast: more) {
    .rule {
      height: 2px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .progress i {
      transition: none;
    }
  }
</style>
