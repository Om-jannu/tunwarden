# SPEC: "Nine forty-one" (storyline 1)

```text
GOAL:    A backend engineer who has lived "my tunnels died overnight" recognises the morning,
         and remembers one thing: one login brings every tunnel back.
OUTPUT:  HyperFrames, 1920 x 1080, 30 fps, landscape.
TIME:    30.5 s x 30 fps = 915 frames. No tempo-locked cuts: the actions are the clock
         (music, if any, is a bed under them; see SOUND).
```

## The film in one line

Four terminals print the same error. Tunwarden names the cause, one click on **Log in** runs the login, and every row comes back. The line that travels through the whole film is **`Reauthentication failed`**: the first red line in the first terminal, the app's own banner text, the last row turning green.

## Facts on screen (every one traces to the source)

| On screen | Source |
| --- | --- |
| `Reauthentication failed` (the red phrase) | the `expired` pattern in `crates/tunwarden-cli/example-config.toml` and the site docs |
| gcloud error line, `You are now logged in as [me@example.com].` | gcloud's own wording; the second also in the site's captured transcript (`apps/web/src/content/transcript.ts`) |
| The window, banner, rows, group headers, sidebar, dialog | screenshots of the app's own front end (`apps/desktop`, 0.2.0) running on its sample data: `promo/assets/ui/` |
| "The google login has expired", "Tunnels in staging, prod stopped. They start again on their own after you log in." | the app's banner copy |
| "Logged in. Restarting staging-db, staging-api, prod-db, prod-api." | the app's dialog copy (`Views.tsx`), with this film's four tunnel names |
| "Free and open source. Local only. No account." | `PRODUCT.md` (Positioning, Capabilities) |

Not claimed anywhere: speed, counts of users, time saved. The four tunnels and their hosts are made up (the example config's style), as in the existing site video. The clock reads 09:41 as a prop.

## LOOK

- **World 1, "the bad morning":** ground flat `#56627a` (the portal's stone), no texture. Terminals are `#12171e` windows, radius 14 px, shadow offset 0/18 px, blur 40, 35% black. Ink for the clock and top line: `#12171e`. Red `#f0645a`, terminal text `#e7e5dd`.
- **World 2, "the product":** full-bleed. The app's own dark ground `#171e1b`; the real screenshots, never redrawn. Status colours exactly the app's: green `#3cc27a`, amber `#e3a43b`, red `#f0645a`.
- **World 3, "the calm":** the brand's paper `#f6f5f1`, ink `#1d2420`, the one accent `#1e9e5a` (the app's running green on paper) on exactly one word of the claim.
- **Type:** display and titles Inter 700 (tracking -2%); logs and the clock JetBrains Mono. Title sizes: top line in World 1 56 px; claim 112 px; wordmark 120 px; tagline 40 px (500); CTA 40 px mono. Nothing meant to be read under 26 px after any push.
- **The medium:** product UI is the product. The app window is shown at 0.667 of its screenshot size when whole, 1.0 when a row or a banner is the subject (UI text then 28 px). Never tilted, never floating small in empty space.
- **Light and depth:** window shadow 0/24 px, blur 60, 30% black on paper; terminals as above; no glow, no grain, no vignette.
- **Pixel art:** the portal mark is the brand's exact 32 x 32 grid drawn at 9x (288 px). Whole-number scale only.

## OBJECTS

- **Terminal:** `#12171e` body, a 36 px title bar `#1b2330` with the tunnel's name, three 12 px dots, mono 24 px text on a 34 px line, a block cursor.
- **Cursor:** white arrow with a dark outline, 56 px tall (5% of the frame), enters from off-screen, its click causes the dialog on the same frame.
- **The app window, banner, rows, dialog:** the screenshots in `promo/assets/ui/`; rows, headers and the sidebar summary are cut from them by exact band so they can change state one at a time.
- **The mark:** `assets/brand/b-signal-failed.svg` (red lamp), then `b-signal-running.svg` (green lamp).

## MOTION

- **Arrivals** `power4.out`; **camera moves and floods** `power2.inOut` 0.5-0.7 s; **exits and zoom-through** `power3.in`, 40-50% shorter than the entrance. No spring on opacity or colour; the window uses `back.out(1.2)` once, on the end of the pull-back (damping about 0.8).
- **Titles:** per word, blur 6 px to 0 and opacity 0 to 1 in 0.13 s, 0.09 s apart, no translate; held dead still; exit as one blur-out of 0.2 s. No title is ever slid.
- **Row state changes:** a blur swap on one stage, 0.18 s (out: opacity 0 + 8 px blur; in: blur to 0), rows 0.5 s apart in the payoff, 0.12 s apart for the amber "starting" flicker.
- **Camera (app scene):** four framings on one wrapper, tweened with `x`, `y`, `scale`: whole window (scale 0.667), banner (1.0, reading), buttons (1.0, panned right), rows with sidebar (1.0). Each move 0.5-0.7 s.
- **Transition seams (4 kinds):** (1) object becomes the world: terminal 1 grows past the frame (clip-path from its rectangle, 0.6 s `power2.inOut`) into the app's ground; (2) blur swap for state changes inside the app; (3) colour flood: the dark ground fades to paper while the window shrinks and moves (0.6 s); (4) the end card's mark carried in with a blur-in. One hard cut inside the product (dialog in) caused by the click.

## SHOTS (frames at 30 fps; global time in seconds)

| # | Time | Frames | Hero move | The viewer reads | Sound | Hands off to |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 0.0-2.0 | 0-60 | four terminals already on screen with their commands; red errors print one after another, 5 frames apart | `Reauthentication failed` four times, clock 09:41 | key ticks (one lane, 2 takes) | the top line |
| 2 | 2.0-4.8 | 60-144 | top line, per word: "Four tunnels. One expired login." | that sentence, held 2.0 s | quiet | terminal 1 types |
| 3 | 4.8-7.0 | 144-210 | terminal 1: `gcloud auth login`, then `You are now logged in as [me@example.com].`; top line becomes "Log in. Then restart each one." | the old way: do it all by hand | key ticks | terminal 1 grows |
| 4 | 7.0-7.6 | 210-228 | terminal 1 (a clip-path from its rectangle) grows past the frame; the rest blur out | (the dark ground fills the frame) | whoosh (once) | the app |
| 5 | 7.6-9.4 | 228-282 | the app appears whole (blur 8 px to 0, 0.2 s), then pushes to the banner | banner: "The google login has expired / Tunnels in staging, prod stopped. They start again on their own after you log in." held 1.6 s | none (the product appears into near silence) | cursor |
| 6 | 9.4-11.6 | 282-348 | camera pans right to the buttons; the cursor enters from off-screen and clicks **Log in** at 11.5 | the cursor lands on **Log in** | click | the dialog |
| 7 | 11.6-14.2 | 348-426 | the real dialog appears on the click frame, 3 real states (start, mid, done) | "Logged in. Restarting staging-db, staging-api, prod-db, prod-api." held 1.5 s | quiet | rows |
| 8 | 14.2-17.2 | 426-516 | dialog out; camera to rows + sidebar; rows blur-swap failed to starting (amber) 0.12 s apart, then to running (green) 0.5 s apart; sidebar "4 failed" to "4 running" | every row turning green, in order | pop per row (4, 2 takes); the one riser into the last row | banner collapse |
| 9 | 17.2-18.4 | 516-552 | blur swap to the no-banner state ("1 expired" disappears); pull back to the whole window | all four green, "4 running", 1.2 s still | none | the flood |
| 10 | 18.4-21.0 | 552-630 | dark ground floods to paper (0.5 s); the window shrinks to 0.42 and settles under the claim | (the window on paper) | none | claim |
| 11 | 18.9-24.5 | 567-735 | claim per word: "One login." then "Everything back." (the word "back." in `#1e9e5a`), last line held 2.4 s | "One login. Everything back." | music resolves | end card |
| 12 | 24.5-30.5 | 735-915 | the red-lamp mark carried in (blur 10 px to 0, 0.4 s); at +0.8 s the lamp goes green; "Tunwarden" wipes in beside it; tagline; CTA | "Tunwarden", "Free and open source. Local only. No account.", `github.com/Om-jannu/tunwarden` held 2.5 s | one soft click on the lamp; music fades under the card | end |

(Shots 10 and 11 overlap: the claim begins as the window settles.)

## SOUND

- No voiceover, no captions. The old way is near silence plus key ticks; music enters when the product appears (shot 5) and resolves at the claim (shot 11), fading under the end card.
- Effects only on visible causes: key ticks on typing, one whoosh on the terminal growing, a click on the cursor click, a pop per row going green, one riser into the last row. Two to three takes rotated; no synthesised tones, chimes or dings.
- **A music bed and sound files come from `/media-use` (free local sources).** If no source is available, deliver silent and say so; do not synthesise in code.

## BANNED (the defaults, plus what this film must not become)

- a black or navy void with small things floating in it (the app is full-bleed; the claim window is 63% of the frame width);
- glow, bloom, neon, particles, glass cards, gradients;
- everything centred, everything fading in, everything sliding up;
- titles that move after they land;
- corner labels, brackets, HUD readouts; the logo docked in a corner;
- three cards in a row; a feature list; a title over a dimmed screenshot;
- "Introducing", "Meet", "unlock", "seamless", "supercharge", "effortless", "in seconds";
- a drawn imitation of the app's UI: rows, banner, dialog are the real screenshots;
- a made-up number or time saved.

## QA (frames to check, and what each must show)

| Frame | Must show |
| --- | --- |
| 0 | four terminals with commands, at least one red `Reauthentication failed` already printed, "09:41"; never empty |
| 100 | "Four tunnels. One expired login." fully landed, still |
| 200 | terminal 1 at about half its growth, the others blurring out |
| 260 | the banner readable (text 26 px or more) |
| 345 | the cursor on **Log in**, the button not covered |
| 400 | the dialog with "Logged in. Restarting staging-db, staging-api, prod-db, prod-api." |
| 470 | two rows green, two amber or red, sidebar not yet changed |
| 540 | all four rows green, sidebar "4 running", no banner |
| 600 | window on paper, shrinking, no overlap with the claim |
| 700 | "One login. Everything back." complete, "back." in green, nothing else moving |
| 800 | red mark becoming green, wordmark landed |
| 900 | the end card, held still, text 40 px or more |
