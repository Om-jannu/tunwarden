# Tunwarden promo: three storylines

Nothing is built for any of these until one is picked. Facts come from `PRODUCT.md`, `README.md`, `CHANGELOG.md` and the app's own copy. There is no evidence on hand (no users, numbers or testimonials), so none appears on screen.

**The one thing:** Tunwarden keeps tunnels running, and when one can't run it says why and what to do.
**One viewer doing one real task:** a backend engineer who reaches a database and an internal service through gcloud and ssh tunnels, on a morning when the login has expired.
**The real thing that travels through the film:** the line `Reauthentication failed`, which is the `expired` pattern from the example config, from the first terminal to the last row turning green.

## 1. "Nine forty-one" (recommended)

- **Device:** a moment in someone's day. **Form:** object-to-object chain.
- **What it is:** five terminal windows each print the same error. Tunwarden's own banner names the cause ("The google login has expired") and says what happens next ("They start again on their own after you log in."). One click on Log in and every row comes back.
- **First two seconds:** frame 0 is a wall of five terminals, each with a red `Reauthentication failed` line, a clock reading 09:41 in the corner; the lines print one after another.
- **Beats:** hook (the wall of errors) → tension (retyping five commands; the tunnels you forgot are still dead) → reveal (the Tunwarden window slides in over them: "Tunnels in staging, prod stopped.") → proof (Log in, the login runs, "Logged in. Restarting prod-api.", the rows go failed → starting → running) → payoff (all rows green at once) → claim ("One login. Everything back.") → end card (the portal mark, `tunwarden init`).
- **Look:** the app's own ground (warm near-black green), the product's mono for logs, status colours only where state is shown (green, amber, red); terminals are flat windows, no glow. The portal lamp is the one accent: lit on the end card.
- **Sound:** keyboard and soft error ticks while it fails; one click on Log in; a rising tone as each row turns green; sparse low pulse underneath; no voiceover.

## 2. "Follow the lamp"

- **Device:** the object is the explanation. **Form:** an endless zoom.
- **What it is:** the camera starts on the tray icon, a lamp that is red, and keeps diving: into the popover, into the failed row, into the log, into the one line that says why ("missing tool: aws was not found on PATH"), where the next step appears. Each dive enters through the thing just shown.
- **First two seconds:** a menu bar at huge scale, the tray lamp red, the camera already moving toward it.
- **Beats:** hook (the red lamp) → tension (the popover: four failed rows, truncated reasons) → reveal (name) → proof (open the row, read the log, the fix, restart) → payoff (the lamp turns green at the same scale it began) → claim ("Every failure says why.") → end card.
- **Look:** macOS-style desktop ground, the tray at 16 px scaled by whole numbers (pixel art stays on its grid), the real popover and log pane as the world.
- **Sound:** a low drone that resolves to a chord when the lamp goes green; typing and clicks; no voiceover.

## 3. "The warden's rounds" (the bold one)

- **Device:** a character does the work. **Form:** a flight through one world.
- **What it is:** a side-scrolling pixel-art level. The warden walks a long tunnel, checking a lamp at each door (prod, staging, rds). One lamp is out because a key has expired; the warden takes it to the one door that gives a new key, and every lamp lights in order. Then the level opens into the real app window for the proof.
- **First two seconds:** the pixel portal, a warden with a lantern at its mouth, three lamps in the dark ahead; one flickers red.
- **Beats:** hook (the dark tunnel) → tension (lamps going out) → reveal (the portal becomes the app icon) → proof (the real window: Log in, rows return) → payoff (the level's lamps all lit, camera pulls back) → claim → end card.
- **Look:** exact-grid pixel art at whole-number scale (the brand's portal, lamp and warden), the real app in the middle.
- **Sound:** chiptune-adjacent but sparse; footsteps; lamp lighting chimes.
- **Risk:** the warden's look (friendly or serious) is still undecided in `PRODUCT.md`, so this one needs that decision first.

## Recommendation

**1.** It is the product's signature moment, a stranger recognises it without explanation, the app's own text carries the story, and the proof is one real result improving in front of the viewer. 2 is the strongest camera idea but it argues a smaller claim; 3 is the most memorable but needs the mascot decision and the most new art.

## Assumptions to confirm

- 30 to 40 seconds, 1920×1080 at 30 fps, landscape. (A vertical cut can follow.)
- Music and sound on the visible actions; no voiceover and no captions.
- The product UI is captured from the app's own front end running on the example config's sample data (made-up hosts), the same way the existing site video was made, so it shows the current 0.2.0 screens including the new group headers.
- Nothing paid: free local music and effects. A HeyGen voice or avatar is not used.

---

# More storylines (added later; none built)

Each uses only behaviour the product already has (`PRODUCT.md`, README, `CHANGELOG.md`).

## 4. "Nobody noticed" (quiet when healthy)
- **Device:** a moment in someone's day. **Form:** one continuous take, a workday on one screen.
- An engineer works through a morning (editor, a call, a query through `staging-db`). The Wi-Fi drops and the laptop sleeps. In the corner, the tray lamp goes amber, then green. She never looks at it. Only the log shows `retry 1/10`, then `ready`.
- First two seconds: the green tray lamp over a busy desk. Claim: "Quiet when healthy." Real UI: the tray icon and the log pane (the 0.1 `reconnecting.png` screen has the real retry lines).

## 5. "Monday, one command"
- **Device:** life before and after. **Form:** split screen to one.
- Before: twelve terminal tabs, three of them wrong. After: `tunwarden switch work` stops everything else and starts the group; the rows settle. Uses the 0.2.0 group headers and "Only these".
- First two seconds: twelve tabs, the cursor hunting. Real UI: the group headers, `tunwarden switch work`.

## 6. "You rebooted"
- **Device:** the result first. **Form:** object-to-object chain (power button, login screen, tray, rows).
- The laptop restarts. After login the tray lamp is already green: autostart brought the daemon back, and the tunnels that were running are running again.
- First two seconds: a black screen, the Apple logo or Windows spinner. Claim: "It was running before. It's running now."

## 7. "Prod asks first"
- **Device:** a moment in someone's day. **Form:** cut on the beat.
- Late, tired, "Start all". The `production` badge, the confirmation: "Start a production tunnel?" It asks; the right one starts. Safe by default, shown as a close call.
- First two seconds: a cursor over **Start all** and the purple `production` badge.
