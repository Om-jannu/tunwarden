# Releasing

How a version goes out, what to check by hand first, and what is not set up yet. Written from the workflows in `.github/workflows/`.

## What a release is made of

Three separate pipelines, in this order:

| Step | Workflow | Starts | Produces |
| --- | --- | --- | --- |
| 1. CLI | `release.yml` (cargo-dist) | pushing a tag `vX.Y.Z` | The GitHub Release with CLI archives for macOS, Linux (musl) and Windows, and the shell and PowerShell installers. |
| 1b. Extras | `release-extras.yml`, `publish-crates.yml` | called by step 1 | `.deb`, `.rpm`, the Scoop and Homebrew files; and `cargo publish` of `tunwarden-core` and `tunwarden-cli`. |
| 2. Desktop app | `app-release.yml` | by hand: Actions → Desktop app release → Run workflow, with the tag | `.dmg`, `.msi`, `.exe`, `.deb`, `.rpm`, AppImage added to the same Release. |

The app is a separate step because every version tag already starts the CLI release, and the Release must exist before the app's files can be added to it.

A tag with a suffix (`v0.2.0-rc.1`) makes a prerelease: the crates are not published and nothing is promoted. Use one to rehearse. The tag must match the crate version exactly (`v0.2.0-rc.1` needs version `0.2.0-rc.1`).

**A prerelease cannot build the Windows `.msi`.** WiX accepts only a numeric pre-release identifier, so `0.2.0-rc.1` fails the Windows job of **Desktop app release** (Linux and macOS build). Rehearse only the CLI release with an `-rc` tag, or run the desktop workflow for the final version only.

## Before you tag

1. **`main` is green.** The CI run on the commit you will tag passes on every job, including `e2e` on Linux and Windows.
2. **Pick the version.** While the version is below 1.0, a new feature bumps the minor number (`0.1.0` to `0.2.0`) and a fix bumps the patch number.
3. **Set the version everywhere with one command:** `node scripts/set-version.mjs 0.2.0`. It changes `Cargo.toml`, the `tunwarden-core` dependency in `crates/tunwarden-cli/Cargo.toml`, `apps/desktop/package.json`, `apps/desktop/src-tauri/tauri.conf.json` and `apps/web/package.json`, and updates the workspace crates in `Cargo.lock`. It stops if any file no longer looks the way it expects, so a changed file cannot go out with the old number.
4. **Check `CHANGELOG.md`.** The version needs a `## 0.2.0` section. The **Desktop app release** workflow copies that section into the GitHub Release body (a prerelease such as `0.2.0-rc.1` uses its base version's section) and adds the install note. Without a section it warns and the Release gets only the install note.
5. **Check by hand** what automation cannot see (next section).

## Checks that stay manual

WebDriver cannot click the tray icon, and it does not support macOS at all. Do these on each OS before a release, using a build from `main`:

**Every OS**
- The tray icon appears, and its colour follows the state: green when everything started runs, amber while connecting, red on a failure or expired login, grey when nothing runs.
- Left-click opens the popover. Clicking elsewhere closes it. Its button for the main window shows the main window.
- Closing the main window hides it; the tray stays. Quit offers "Keep tunnels running" and "Stop all tunnels".
- Start, stop and restart a real tunnel. Expire a login (or use `check` with a failing command) and confirm the banner and the Log in button.
- Upgrade over an older version with tunnels running (see "Upgrading" below).

**macOS:** the popover sits in front of other apps, including full-screen ones, and does not steal focus. The icon is readable in light and dark menu bars.

**Windows:** the popover opens near the tray and the taskbar, including on a second monitor. Autostart, switched on in the app's Settings, starts the app hidden at login, with no console window.

**Linux:** the icon shows on GNOME with the AppIndicator extension, and on KDE. On a desktop without AppIndicator support the main window must still be reachable (launch the app a second time).

## Cutting the release

1. Rehearse with a prerelease: `node scripts/set-version.mjs 0.2.0-rc.1`, commit, push, wait for CI, then `git tag v0.2.0-rc.1 && git push origin v0.2.0-rc.1`.
2. Watch `release.yml`. Install from the Release on a clean machine: `curl ... | sh` on macOS or Linux, the PowerShell line on Windows.
3. **Wait until `release.yml` has finished and the Release exists**, then run **Desktop app release**. If the app workflow creates the Release first, the CLI `host` job fails with "a release with the same tag name already exists" (it did for v0.2.0; the fix was to download the run's `artifacts-*` and `gh release upload` them). Run it: Actions → Desktop app release → Run workflow. Choose **the tag** (`v0.2.0-rc.1`) in "Use workflow from", not `main`, so the app is built from exactly what you tagged, and type the same tag in the box. Tick "draft" if you want to review first. Download each installer and run the manual checks above.
4. When it is good, run `node scripts/set-version.mjs 0.2.0`, commit, push, wait for CI, tag `v0.2.0`, push the tag, and repeat steps 2 and 3. For a non-prerelease tag, `publish-crates.yml` publishes to crates.io. It needs the `CARGO_REGISTRY_TOKEN` secret.
5. Copy the Homebrew formula (`tunwarden.rb`) and the Scoop manifest (`tunwarden.json`) from the Release into `Om-jannu/homebrew-tap` (`Formula/`) and `Om-jannu/scoop-bucket` (`bucket/`). Nothing pushes to those repositories for you.

## Upgrading: the daemon outlives the app

The daemon keeps running when the app or the terminal closes, so after an upgrade the new app or CLI can meet an old daemon. That is why the protocol number goes up whenever a release changes what a daemon must know (`PROTOCOL` in `crates/tunwarden-core/src/proto.rs`, with its history above it). Version 0.2.0 raised it from 1 to 2, because a 0.1 daemon rejects the new `health_check` config field.

What users see on the first launch after upgrading:
- The CLI says the running daemon speaks another protocol and to run `tunwarden daemon restart`.
- The app shows "The running daemon is a different version" with a **Restart daemon** button.

Both restarts keep running tunnels. They work against the old daemon because `Client::connect_any_version` greets it in the older protocol. A daemon *newer* than the client cannot be reached this way; the answer there is to upgrade the client.

**When you change the protocol again:** raise `PROTOCOL`, add a line to its history, and keep `shutdown` and `stop` working across the change, since they are what the restart relies on. `an_older_daemon_is_refused_by_connect_but_can_still_be_stopped` in `crates/fake-tunnel/tests/daemon.rs` guards that. Do not raise it for changes an old daemon can ignore, such as an optional field.

## Not set up yet

**macOS signing and notarisation.** Releases are ad-hoc signed (`"signingIdentity": "-"` in `tauri.bundle.conf.json`), so Gatekeeper asks users to approve the app in System Settings. To fix it you need a paid Apple Developer account and a **Developer ID Application** certificate. Tauri's guide ([macOS signing](https://v2.tauri.app/distribute/sign/macos/)) uses these repository secrets: `APPLE_CERTIFICATE` (the exported `.p12`, base64), `APPLE_CERTIFICATE_PASSWORD`, and the signing identity in `APPLE_SIGNING_IDENTITY`. For notarisation, either the App Store Connect key (`APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_PATH`) or an Apple ID and app-specific password (`APPLE_ID`, `APPLE_PASSWORD`). Then replace the ad-hoc identity, and replace the "macOS signature is complete" step in `app-release.yml`, which checks for the ad-hoc signature.

**Windows signing.** Unsigned installers show SmartScreen, and Windows 11 with Smart App Control on blocks unknown unsigned apps outright ([Windows signing](https://v2.tauri.app/distribute/sign/windows/)). You need a code signing certificate (not an SSL one); the guide covers OV certificates and Azure Key Vault, and a custom sign command for EV certificates. For an OV certificate it uses the secrets `WINDOWS_CERTIFICATE` (the `.pfx`, base64) and `WINDOWS_CERTIFICATE_PASSWORD`, plus `certificateThumbprint`, `digestAlgorithm` and `timestampUrl` under `bundle.windows`.

**Auto-update.** Not built. It needs the Tauri updater plugin, a signing key pair for update packages (separate from the OS certificates), the public key in `tauri.conf.json`, and the private key as a secret. Do signing first: an updater that installs unsigned builds is a poor base.

## Decisions made

- **The app and the CLI ship together**, one version number, so `0.2.0` is both.
- **Unsigned for now.** Signing needs certificates that have not been bought. Every Release says how to open an unsigned app, and `app-release.yml` still checks that the macOS bundle has a complete ad-hoc signature (a partial one makes macOS call the app "damaged"). Revisit when a certificate is available: the steps are under "Not set up yet".
