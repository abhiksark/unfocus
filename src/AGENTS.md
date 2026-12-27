<!-- src/AGENTS.md -->

# Frontend

This file applies to `src/**` and frontend assets in `static/fonts/**`. Follow
the root `AGENTS.md` as well. Read `src-tauri/AGENTS.md` for native-interface
changes and `scripts/AGENTS.md` before changing generated assets.

SvelteKit 3 uses the static adapter and Svelte 5 runes. Write runes syntax
(`$props()`, `$state()`, `$derived()`); do not introduce Svelte 4 patterns such
as `export let` or `$:` reactive statements.

## Design tokens

- Color, spacing, radius, and font tokens are declared once, as `:global(:root)`
  in `src/routes/+page.svelte`. Never declare them again from a component. Two
  `:global(:root)` blocks leave the winner dependent on stylesheet order, which
  Svelte does not guarantee.
- Spacing is `--s1` to `--s6` (4, 8, 12, 16, 24, 32). Radius is `--r-control`
  and `--r-button` only. `--display`, `--sans`, and `--mono` are the shared font
  stacks. Newsreader carries only reflective display moments; native sans owns
  body and interface copy, and native monospace is reserved for timing and
  technical evidence. Mark deliberate role boundaries with `data-type-role`.
- Use 400, 500, 600, or 700 for native UI weights instead of fractional values
  that collapse differently across platforms. Newsreader display copy may use
  weight 450 through its variable font. Keep essential metadata at least
  `0.75rem`; compact, aria-hidden chart scaffolding may remain smaller.
- Use a token where one matches the value exactly. Where none matches, keep the
  literal rather than snapping to the nearest step; the overlay's spacing is
  tuned against monitor height and a 2px snap moves it.
- `--accent` marks live state and the primary action: the state dot, the day
  strip's active bars and legend swatch, the elapsed-progress fill, and the
  focus ring on timing inputs. Give each context at most one primary button, so
  the reminder actions and the timing editor may each carry one while the editor
  is open. Do not spend it on section labels, secondary controls, or decoration.
- `prefers-contrast: more` raises the token values in `+page.svelte`. A color a
  component hardcodes is excluded from that and can invert the intent, so check
  hover and focus states against the raised values, not just the resting ones.
- Declare a rule only in the component whose own markup uses it. Svelte warns on
  a selector that matches nothing and the gate runs at zero warnings, so a class
  cannot be declared ahead of its first use.

## Activity strip and break ledger

- `today-activity.ts` formats the rolling-window summary from
  `get_today_activity`. Keep raw presence/away copy observational (active / away
  / deep blocks) so stepping away or resting is never penalized; focus
  gamification (live focus state, focus goals, streaks, and scores) belongs to
  the dedicated focus layer and stays strictly local-only. Empty, loading,
  probe-unavailable, and error captions stay distinct and note that the timer is
  unaffected.
- The strip's time axis derives client-side: `stripAxisTicks` converts the
  payload's `windowSeconds` and the render-time clock into round-hour ticks, so
  no timestamp crosses the Rust boundary. Labels use `Intl.DateTimeFormat` with
  the system locale; never hardcode a 12- or 24-hour format.
- The day start is a display preference in browser storage
  (`day-start.ts`, key `unfocus.day-start-hour.v1`), never in
  `reminder-settings.json`. The timer must not read it. `stripAxisTicks` takes
  the hour and flags exactly one matching tick per local day, so a day start
  already on the four-hour grid is marked rather than duplicated.
- The strip is presence-only (OS idle). Never request or display keylogging.
- `ActivityStrip.svelte` and `activity-strip.ts` present the 48 half-hour bins
  as stacked active, away, and unclassified shares. Unclassified coverage must
  never be labeled as away or attributed to a specific cause. Interval details
  support pointer and roving keyboard focus. The range and bars share the
  activity refresh capture time, including retained stale summaries.
- Dashboard break markers use the existing bounded `get_break_range` read,
  refreshed on outcome-count changes or every thirty seconds while this view
  has fresh data. Fence late responses on view changes and unmount. Markers
  describe recorded outcomes, not completed rest or the earlier pre-break cue.
- `break-summary.ts` formats calm counts from `get_break_summary`. Day captions
  must not re-list the grid counts; mute zeros in the break grid, show
  skipped, moved, and ended-early counts only once they occur, and never
  penalize taking or skipping breaks with competitive framing.
- `history.ts` owns the main-window History shape: three 30-day native query
  partitions materialized as one Monday-aligned 90-day activity calendar, plus
  local day-start boundaries and a selected day's 24 wall-clock hour slots.
  Calendar intensity uses fixed confirmed-active thresholds; no data and zero
  active minutes stay distinct. Keep the saved day-start preference as a
  display preference only. It still must not affect reminder timing or probe
  behavior.
- `history-loader.ts` and `HistoryView.svelte` demand-load the three daily
  activity partitions only after History opens. Selecting a day requests only
  that day's hourly `activeMs`, `afkMs`, and `longestActiveMs` buckets plus
  chronological privacy-safe `{atMs, kind}` break outcomes. A slower prior
  selection must never replace the current detail.
- History stays observational. It may summarize activity and break outcomes,
  but it must not change reminders, probes, overlays, or developer mode
  behavior.

## Window routing and native events

- `tray-panel` renders only `TrayPanel` on its native macOS window, with no
  dashboard polling or preference initialization. Its visible-only status
  reads and display clock cannot execute a break. Opening generations fence
  stale responses; only the initiating opening shows the three-second
  countdown and Cancel. Reopening a pending request shows normal status with
  Take a break disabled. Unknown window labels render an inert surface.
- Window labels route rendering:
  `overlay-<run>-<index>-<count>-<duration>-<deadline>` renders `BreakOverlay`,
  `cue-<run>-<deadline>` renders a scheduled `PreBreakCue`,
  `cue-preview-<run>-<deadline>` renders its Developer preview, and `main`
  renders the dashboard. Invalid overlay or cue labels render their safe
  empty/close path.
- The label is the only channel for overlay and cue parameters. Keep each
  format and parser synchronized with the Rust side. `PreBreakCue` receives
  its `macos` or `linux` presentation choice from the trusted native
  initialization value, never from a label or arbitrary browser value.
- Before a hidden Linux or macOS overlay is revealed, `BreakOverlay` decodes the bundled
  scene and invokes `overlay_scene_ready`. Do not replace that with page-load
  readiness; page load does not guarantee a mounted keyboard handler or a
  decoded first frame. On macOS, the first overlay receives native keyboard
  focus only after all scenes are ready; the notch cue still never takes focus.
- Before a cue reveal, `prepare_pre_break_cue` returns native display layout
  while the window is hidden. Apply it and paint before requesting visibility;
  discard stale preparations after cancellation. Layout never comes from a label.
- `PreBreakCue` invokes `set_pre_break_cue_visibility` only when its visible
  stage changes. Keep the native cue hidden during the quiet interval; CSS-only
  transparency can leave a stale card in WebKitGTK's X11 surface.
- Scheduled cues have a four-second heads-up, quiet interval, final ten-second
  horizon/countdown, and handoff until the overlay is ready. The macOS
  presentation expands two 64-point black wings around the measured camera notch
  on the active display, with curved shoulders inside native transparent margins
  and a compact top-center pill fallback. An empty mint ring drains against the
  deadline beside soft-white, tabular system-font timing and a 27×30-point skip
  target; a matching `+5` postpone target sits at the outer edge of the other
  wing. Only these targets accept pointer events after expansion, and their
  geometry must match `pre_break_cue/interaction.rs`. A successful
  skip confirms for 450 ms and retracts for 350 ms; a failed request never claims
  success. Preview skips only dismiss that preview; scheduled skips preserve
  the following break deadline. Qualified
  X11 uses the same compact 200×36 pill on the primary display, 12 logical
  points below the work-area top. Do not infer macOS qualification from this code.
- The macOS and qualified X11 Developer preview has the fixed 17-second
  `4 + 2 + 10 + 1` heads-up/quiet/horizon/handoff lifecycle. It is main-window-only and must
  not change reminder timing, probe behavior, overlays, settings, or
  reflection data. A scheduled cue preempts a preview; an active overlay
  prevents a preview from starting.
- `BreakOverlay` ignores Space and Escape for 1.5 seconds after it first gains
  keyboard focus, so typing meant for another app cannot end a break. Never gate
  the End break button on that grace.
- Overlay events carry a `runId`; filter on it in every handler.
- An untargeted `listen()` receives events from every run. Pass the current
  window label as `target` so the Rust side can scope delivery.
- `break-grid.ts` mirrors the grid arithmetic in
  `src-tauri/src/reminder/schedule.rs`. The two implementations cannot share
  code, so the shared test table in `break-grid.test.ts` is the only guard
  against drift. Change both sides together, exactly as the overlay label
  parsers are kept synchronized.

## Break scene

- `static/break-scene.jpg` is the bundled 4K delivery derivative of the
  first-party source and provenance retained under `scripts/asset-sources/`;
  the source itself is not native 4K. Update the source, derivative, hashes,
  and provenance together if the artwork changes.
- Preserve the golden-ratio artwork composition: keep the asymmetric summit
  around the left `38.2%` line and the horizon and return light around the
  lower `61.8%` line. Center the functional interface and its supporting
  contrast and return-light fields on every viewport; asymmetry belongs in the
  landscape, not the reading axis. Use smooth `61.8:38.2` elliptical fields
  and golden-section Bezier easing, not a literal spiral ornament.
- Legibility and crop safety override the golden grid. Keep the interface
  centered on constrained and portrait-like viewports, keep the focal summit
  in frame, and retain a minimum 44 px control target.
- Select the local-time palette once from the shared run start
  (`deadlineMs - durationSeconds * 1_000`): dawn is 05:00–09:00, day is
  09:00–17:00, dusk is 17:00–21:00, and night is 21:00–05:00. Use the device's
  local hour, hold the result across every monitor for the complete break, and
  never add a location permission, network lookup, live palette change, or
  timer dependency.
- The full-viewport artwork and selected local-time veil stay static. The only
  scene-state change is one localized amber return light with a one-shot
  opacity transition; never add continuous full-viewport motion or repainting.
  A repainted full-screen gradient previously reached 217% CPU.
- `prefers-reduced-motion` removes reveal motion and reduces the return and
  dismissal fades to 120 ms. `prefers-contrast: more` strengthens the veil and
  keeps every copy and control state legible across supported crops.
- Derive one-shot presentation delays from `--presentation-offset` so all
  monitors share one visual phase.
- Newsreader is vendored under `static/fonts/` with the OFL and is used only for
  reflective display copy. Overlay timing uses native monospace while labels,
  guidance, and controls use native sans. Do not add font or asset CDNs,
  runtime downloads, or other network-backed scene assets.

## Checks

Run all three with zero errors and zero warnings:

```sh
bun run test
bun run check
bun run build
```

Run the Rust gate from `src-tauri/AGENTS.md` as well when changing commands,
events, labels, Tauri configuration, overlay timing, or another native
interface.
