<!-- README.md -->

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/media/unfocus-horizontal-color-on-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/media/unfocus-horizontal-color-on-light.svg">
  <img
    alt="Unfocus logo: a crescent moon above a distant landscape beside the Unfocus wordmark."
    src=".github/media/unfocus-horizontal-color-on-light.svg"
    width="320"
  >
</picture>

# Unfocus

> **macOS:** pre-1.x packages are ad-hoc signed and not notarized; Apple
> signing is planned for 1.x. macOS remains Preview and Windows experimental.
> See the [installation guide](docs/install.md) for platform limits.

[![CI](https://github.com/abhiksark/unfocus/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/abhiksark/unfocus/actions/workflows/ci.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/abhiksark/unfocus/badge)](https://scorecard.dev/viewer/?uri=github.com/abhiksark/unfocus)
[![Release](https://img.shields.io/github/v/release/abhiksark/unfocus?include_prereleases&sort=semver)](https://github.com/abhiksark/unfocus/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Qualified platform: Linux X11](https://img.shields.io/badge/qualified-Linux%20X11-4f8a66.svg)](#platform-support)
[![Built with Tauri 2](https://img.shields.io/badge/built%20with-Tauri%202-24c8db.svg)](https://v2.tauri.app)

**Take a real break. See your day without turning it into a score.**

Unfocus is a local-first desktop app that reminds you to look away from the
screen and gives you a calm, observe-only picture of how your day went. Breaks
cover every monitor, reflection stays on your device, and there are no streaks,
badges, accounts, or mascots competing for your attention.

<a href="https://peerlist.io/abhiksark/project/unfocus-break-reminder" target="_blank" rel="noreferrer">
  <img
    src="https://peerlist.io/api/v1/projects/embed/PRJH7B8Q8NGEANOE6I6NNKRNGG68E7?showUpvote=false&amp;theme=light"
    alt="Unfocus: break reminder on Peerlist"
    height="72"
  >
</a>

### Watch Unfocus in 58 seconds

See the gentle notch reminder, a screen break, and reflection across your day
and the past 90 days.

https://github.com/user-attachments/assets/198b057d-1cc5-4b7f-be9d-0faa2dddd8c3

Staged macOS preview with illustrative activity data.

[Download](https://github.com/abhiksark/unfocus/releases) ·
[Install guide](docs/install.md) ·
[Changelog](CHANGELOG.md) ·
[Report a bug](https://github.com/abhiksark/unfocus/issues/new?template=bug_report.yml) ·
[Request a feature](https://github.com/abhiksark/unfocus/issues/new?template=feature_request.yml)

## Why Unfocus

A screen-break reminder should help you look away, not give you another
interface to watch. When a break is due, Unfocus places the same calm, static
landscape across every monitor and asks you to focus on something far away. As
the break ends, a warm amber light signals that it is time to return.

On qualified Ubuntu X11 sessions, an optional compact pill appears
briefly on the primary display one minute before a scheduled break, clears out
of the way, then returns for the final ten-second countdown. At zero it stays
visible until the full break scene is ready, then retracts. On macOS Preview
builds, the same optional cue expands black wings around the camera notch on the display you
are using, with an empty mint countdown ring and soft-white timing. Displays
without a notch use the same compact pill as X11. Both presentations share the
countdown ring and skip confirmation. The small skip-forward button beside
the timing skips this break and keeps the following break on schedule. It briefly
confirms “Skipped,” then retracts. Only that target accepts clicks; the panel
does not activate or take keyboard focus.

The dashboard then reflects the rhythm of your day using presence and break
outcomes. It does not grade your productivity, gamify consistency, or use that
history to control the reminder timer.

## Features

### Breaks that feel like breaks

- Covers every monitor with a synchronized full-screen break
- Gives scheduled breaks an optional pre-break cue:
  a compact pill on qualified Ubuntu X11, or notch wings on the active display
  in macOS Preview, both with a countdown ring and skip control
- Uses a bundled, first-party landscape that stays still throughout the break
- Selects one cool-biased palette from local device time and holds it across
  every display; amber light signals that the break is nearly complete
- Defaults to a 20-minute work interval and a 20-second break, configurable
  from 1–120 minutes and 3–30 seconds
- Supports a fixed 30-minute pause, immediate breaks, break previews, and early
  exit with Space or **End break**
- Uses idle and fullscreen signals where supported to avoid interrupting you
  while you are already away or presenting
- Keeps the timer running if a platform probe is unavailable or fails

![Unfocus break screen with a distant landscape, a rest reminder, and the remaining break time](.github/media/break.png)

*A moment to look beyond the screen. Captured from the current break-screen component.*

### Reflection without judgment

- **Your day** shows a rolling 24-hour view of active and away time
- History shows the newest 90 local days in a compact activity calendar, with
  hourly activity and break outcomes for a selected day
- Break outcomes distinguish shown breaks, natural rest, manual rest, and
  breaks held for fullscreen
- Presence comes only from keyboard and mouse idle signals; Unfocus never
  records which keys you press
- Reflection is observe-only: it never pauses, skips, or advances the timer

![Unfocus dashboard showing seven active hours, two hours away, and recorded break outcomes](.github/media/dashboard.png)

*See active time, time away, and recorded breaks together. Current UI with illustrative activity data.*

![Unfocus history showing a 90-day activity calendar and hourly detail for a selected day](.github/media/history.png)

*Look back across 90 days, then select a day for its hourly activity and break outcomes. Illustrative data.*

### Local by design

- No account, telemetry, cloud dependency, or packaged-app runtime network
  calls
- Settings, activity history, and break outcomes stay on your device
- The scene and typeface are bundled with the app; there are no asset or font
  downloads
- Developer mode exposes platform signals, connected displays, and probe
  errors when you need to troubleshoot

## Install

Unfocus is beta software. Linux X11 is the only qualified platform today;
macOS and Windows builds are available for early testing.

### Ubuntu and Debian on X11

The preferred Linux installation is the signed public APT repository:

```sh
curl -fsSL https://apt.abhik.ai/public-key.asc \
  | sudo gpg --dearmor -o /usr/share/keyrings/unfocus-archive-keyring.gpg
echo 'deb [arch=amd64 signed-by=/usr/share/keyrings/unfocus-archive-keyring.gpg] https://apt.abhik.ai beta main' \
  | sudo tee /etc/apt/sources.list.d/unfocus-beta.list
sudo apt update
sudo apt install unfocus
```

Confirm that `echo $XDG_SESSION_TYPE` prints `x11`. On Ubuntu GNOME, choose
**Ubuntu on Xorg** at login if necessary and enable the Ubuntu AppIndicators
extension if the tray icon is missing.

Existing alpha installs stay on the frozen alpha channel. To migrate, replace
the alpha source with the beta source before upgrading; the exact commands are
in the [install guide](docs/install.md#migrate-from-the-alpha-apt-channel).

### macOS

Install the beta from the public Homebrew tap:

```sh
brew install --cask abhiksark/unfocus/unfocus@beta
```

Existing Homebrew alpha installs also stay pinned. Migrate without `--zap` so
local application data is preserved:

```sh
brew uninstall --cask abhiksark/unfocus/unfocus@alpha
brew install --cask abhiksark/unfocus/unfocus@beta
```

The macOS 11+ build is ad-hoc signed but not Developer ID-signed or notarized.
On first launch, right-click Unfocus and select **Open**. While running,
Unfocus is intentionally available from the menu-bar icon without a Dock icon
or application menu.

### Other packages

[GitHub Releases](https://github.com/abhiksark/unfocus/releases) provides
`.deb`, `.rpm`, AppImage, Windows, and macOS packages. Verify downloaded assets
against `SHA256SUMS` before installing them. The
[full install guide](docs/install.md) covers package selection, verification,
first launch, updates, troubleshooting, and uninstalling.

## Platform support

Platform labels describe tested behavior, not just whether a package can be
built.

| Platform | Status | Notes |
| --- | --- | --- |
| Linux X11 | **Qualified** | Synchronized multi-monitor overlays, idle detection, fullscreen detection, and AppIndicator tray support. Ubuntu X11 also shows a primary-display pre-break cue. Ubuntu is the primary test environment. |
| macOS 11+ | **Preview** | Idle and fullscreen probes work interactively; scheduled breaks also offer the notch-based pre-break cue. Physical multi-monitor acceptance is not complete. |
| Windows x64 | **Early build** | Idle and fullscreen probes are implemented. Interactive multi-monitor qualification is pending. |
| Linux Wayland | **Unsupported** | Default packages do not provide Wayland probes. |

APT repository metadata is signed with the archive OpenPGP key; the beta
packages themselves remain application-unsigned. The macOS app is ad-hoc
signed but not Developer ID-signed or notarized, and Windows installers are
not code-signed, so platform warnings may appear. Unfocus does not
auto-update; install updates through APT, Homebrew, or a newer release
package.

## Using Unfocus

1. Open the dashboard and choose your work interval and break duration.
2. Leave Unfocus running in the tray. You can pause reminders, resume them,
   take a break immediately, preview the overlay, or reopen the dashboard from
   the tray menu.
3. Open **Your day** for the current rhythm or **History** for earlier local
   activity and break outcomes.

Closing the dashboard normally leaves the reminder running in the tray.
Starting Unfocus again reveals the existing dashboard instead of starting a
second tray or timer. If tray setup fails, the dashboard reports the problem
and closing it exits the app so no unreachable process is left running.

## Build from source

Install the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/)
for your platform, Bun `1.4.5`, and Rust `1.98.0`. The repository pins both
toolchains in `.bun-version` and `rust-toolchain.toml`. The app is built with
Tauri 2, Rust, SvelteKit 3, and Svelte 5.

The frontend build runs Vite with Bun and requires a fresh, non-empty
`build/index.html`. Bun 1.3.5 cannot complete SvelteKit 3's build; use the
repository pin even if Node is also installed.

```sh
git clone https://github.com/abhiksark/unfocus.git
cd unfocus
bun install --frozen-lockfile
bun run tauri dev
```

Before submitting application changes, run the local frontend and Rust gates:

```sh
bun run test
bun run check
bun run build
cargo fmt --check --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features --locked -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --all-targets --all-features --locked
```

Version, dependency, release, and generated-asset changes have additional
named checks in `package.json`.

Linux builds use a source backport of [RUSTSEC-2024-0429](https://rustsec.org/advisories/RUSTSEC-2024-0429.html)
in `src-tauri/vendor/glib-0.18.5`. The version stays `0.18.5` for GTK3
compatibility. Only the two pointer lines from the
[upstream fix](https://github.com/gtk-rs/gtk-rs-core/commit/b5a4071e439bef2b5eea76c3aa25e5ae84839e34)
differ from the original crate. Its archive, patch and provenance are retained
in `scripts/vendor-sources/`; `bun run dependencies:check-glib` authenticates
every file and the Cargo selection. Notices and SBOM generation require that
verification and identify the modified source explicitly.

`bun run dependencies:audit-rust` also scans the original registry GLib identity
using `scripts/vendor-sources/glib-0.18.5.audit.lock`, a Cargo-generated scanner
input, so new GLib advisories still fail. This does not require an advisory
exception for the verified backport. Run its optimized regression on Linux:

```sh
cargo test --manifest-path src-tauri/Cargo.toml --release --all-features --locked --test glib_variant_str_iter
```

Keep the vendored crate unchanged. Review the backport when updating Tauri's
GTK stack; remove it only after a compatible fixed dependency replaces it.
That removal must update the Cargo patch and lock, verifier and audit input,
regression dependency, CI, notices and SBOM metadata together.

## Contributing

Bug reports and focused pull requests are welcome. Normal development targets
`dev`; create a short-lived branch from current `dev` and open the pull request
back into `dev`. The protected `main` branch is reserved for releasable
promotions.

- [Report a bug](https://github.com/abhiksark/unfocus/issues/new?template=bug_report.yml)
- [Request a feature](https://github.com/abhiksark/unfocus/issues/new?template=feature_request.yml)
- [Review the changelog](CHANGELOG.md)

Please report suspected vulnerabilities privately through the
[security policy](.github/SECURITY.md), not in a public issue.

## Support Unfocus

If Unfocus helps you take a break, you can [buy me a coffee](https://buymeacoffee.com/abhiksark)
to support its development. Support is optional; Unfocus is free and open source.

## License

- Unfocus source code and first-party break-scene artwork: [MIT](LICENSE)
- Vendored Newsreader font: [SIL Open Font License 1.1](static/fonts/OFL.txt)
- Dependency licenses and notices: [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt)
