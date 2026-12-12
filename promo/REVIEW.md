# Review: "Nine forty-one" (promo, 30 s)

## Creative calls
- **Built storyline 1** ("Nine forty-one": an expired login kills four tunnels; one click brings them back). Not built: **2 "Follow the lamp"** (endless zoom from the red tray lamp into the log line that explains it) and **3 "The warden's rounds"** (a pixel-art level; needs the mascot decision in `PRODUCT.md`). Both are in `STORYLINES.md`.
- **No voiceover, no captions.** The product's own text carries the words. Music and effects are on.
- **Product UI is real.** The window, banner, rows, group headers, sidebar and the login dialog are screenshots of the app's own front end (0.2.0) running on its sample data, cut by exact row so each can change state on its own. Nothing is redrawn. The four tunnels and their hosts are made up, in the example config's style.
- **The terminals are drawn** (a prop): real gcloud-style lines, with `Reauthentication failed` from the example config's `expired` pattern.
- **Worlds:** stone-blue desk with dark terminals (the bad morning), the app full-bleed on its own dark ground, then the brand's paper for the claim and the end card.
- **The portal's lamp** goes from red to green on the end card, closing the loop with the film's first frame.

## What was measured
- `hyperframes check`: 0 errors and 0 warnings (lint, runtime, layout, contrast, craft, audio).
- Frames looked at: the QA frames in `SPEC.md` on contact sheets, the `snapshot --review` beat frames, the phone-width sheet, and the seam between the terminal and the app (7.2 to 7.9 s).
- Type: no text under the 28 px floor in the drawn parts; the product screenshots are shown at 1.0 scale (28 px text) whenever a row or the banner is the subject.

## What nobody checked
- **The sound was placed by timestamps, not heard.** Music (a 30 s catalog track, started 6 s in so its quiet middle sits under the old way and its peak, at 25.8 s in the track, lands on the claim at about 20.4 s) and eleven effects (typing, whoosh, click, riser, four row pops, lamp click). Levels were set by volume, not measured on a render; render the file and run `npx hyperframes audio <video> --json` to measure loudness and true peak.
- **No render yet.** Only the preview and snapshots exist.
- The gcloud error text on the terminals (`ERROR: (gcloud.compute.start-iap-tunnel) There was a problem refreshing your current auth tokens: Reauthentication failed. cannot prompt during non-interactive execution.`) is reproduced from gcloud's known wording, split across lines and trimmed. Compare it with a real run before publishing.
- Licensing of the catalog music and effects (all from HeyGen's audio catalog through the free sign-in): check their terms for public distribution.

## Weakest shot
- **The establishing shot of the whole app (8 to 8.3 s)** is only about 0.5 s before the camera pushes to the banner, so the viewer sees the window briefly and small. With more time: hold it 1 s and let the red rows read first.
- **The seam at 7.35 to 7.65 s** is a flat dark frame (a deliberate dip with the whoosh's thud), but it is the one place the film is empty.

## Smaller notes (P2)
- Blur-in is used for titles, the app, the tagline and the mark: a little samey.
- The claim window (app on paper) is small; its text is not meant to be read.

## Found while capturing the real UI (not a film issue)
- **Opening the Log in dialog crashed the desktop app in current Chromium** (the Windows web view): an effect returned `scrollIntoView()`'s Promise. Fixed in `apps/desktop/src/components/Views.tsx`, with a regression test and a changelog entry. The same bug is in 0.1.0 on Windows.

## To change something
Everything is HTML: `compositions/wall.html` (terminals and titles), `compositions/app.html` (camera, rows, dialog, claim), `compositions/end.html` (the end card; its three lines are variables). The screenshots are in `assets/ui/` and can be recaptured from the app with the same states.
