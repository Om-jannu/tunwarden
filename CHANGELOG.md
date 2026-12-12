# Changelog

Release notes for each version. The GitHub Release for a version shows its section (see `docs/releasing.md`).

## 0.2.0

**After upgrading, run `tunwarden daemon restart`** (or click "Restart daemon" in the app when it asks). The daemon keeps running when the app or terminal closes, so it can be older than the program talking to it. This release changes the protocol number to make that visible. The restart keeps running tunnels.

### Health checks

A tunnel can now prove it works, not only that its port is open. Add a command that must exit 0:

```toml
health_check = "pg_isready -h 127.0.0.1 -p 5433"
health_timeout_secs = 5      # 1 to 30, default 5
```

While the check fails the tunnel shows `unhealthy` with the reason, and after three failed checks in a row it restarts. At startup the tunnel stays `starting` until the check passes. The check runs apart from the tunnel's own loop, so a stuck check never delays stopping or restarting. `doctor` reports a missing check command, and the desktop app's tunnel form has a field for it.

### Command line

- `tunwarden groups` lists groups and their tunnels. `tunwarden group add GROUP TUNNEL...` and `group remove` change membership.
- `tunwarden switch GROUP` makes a group the only thing running: it stops every other tunnel, then starts the group.
- `tunwarden validate` checks the config without starting anything.
- `tunwarden list --sort name|recent` (recent needs the daemon, which remembers when tunnels started).
- `tunwarden logs --grep TEXT --since 10m` filters a log.
- `tunwarden config-path TUNNEL` prints `path:line` of a tunnel's entry.
- `tunwarden doctor --bundle FILE` writes the report and the end of every tunnel's log to a file for bug reports. It is not redacted: read it before sharing.

### Desktop app

- **The tunnel list can be grouped** by profile, by group, or not at all, with collapsible headers that show "3/4 running" and have **Start all**, **Stop all** and **Only these** (stop everything else, start these).
- **Sort and arrange:** sort by config order, recently started, problems first or name; pin tunnels to the top; set a manual order with the arrow buttons or by dragging. Drag a tunnel onto a group header to add it to that group.
- **Live logs:** new lines arrive as they are written instead of once a second. If the stream breaks, the pane falls back to polling.
- **Undo** after removing a tunnel, profile or login.
- **Open in file** shows which line of the config a tunnel starts on. **Copy report** copies the Doctor report.
- Screen readers hear state changes ("staging-db failed.").

### Security

- On Windows the daemon now requires a secret from a file in your private state directory, so other users on the same machine cannot control it. macOS and Linux already restrict the daemon's socket to your user.

### Fixes

- **Windows: opening the Log in dialog crashed the app** (the window went blank). Current Chromium, which Windows uses for the app, returns a Promise from `scrollIntoView`, and the dialog returned it from an effect. This is in 0.1.0 too.
- `tunwarden daemon restart`, and the app's "Restart daemon" button, can stop a daemon from an older release. Before, a protocol change would have made them fail with the very error they are meant to fix.
- A tunnel that never becomes ready now says why ("not ready within 25 seconds: health check failed: ...") instead of only that it timed out.
- Drag and drop is enabled on Windows; Tauri's file-drop handling would otherwise block it.

### Behind the scenes

- The command line and the daemon were split into smaller modules, with no change in behaviour.
- The desktop app now has end-to-end tests that drive the built app through WebDriver on Linux and Windows.

## 0.1.0

First release: the CLI, the daemon and the desktop app on macOS, Linux and Windows.
