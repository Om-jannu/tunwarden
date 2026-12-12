# Review: 30 s problem-led cut

## Creative calls
- **Problem first.** Three problems drawn as terminals (0-7.4 s), then the app answering each in order; the app's real text carries the proof, a one-line caption names it.
- **"Many more" is shown, not listed:** five 0.6 s flashes of real UI, then the words.
- Dropped from the 45 s plan: "nobody says why" (the banner names the cause) and "twelve tabs" (a glimpse of the group headers).
- Same worlds as `promo/`: stone and dark terminals, the dark app, paper for the end.

## Measured
- `check`: 0 errors. Two warnings kept on purpose: `timeline_track_too_dense` (four timed captions in one scene, a readability note). One info (`container_overflow`: the cropped dialog images, intended).
- Frames looked at: the beats and seams of all three acts, and the production and header shots again after fixes.
- Closing line held 2.0 s or more; no text under the 28 px floor in the drawn parts.

## Not checked
- **Sound was placed by timestamps, not heard.** Music from HeyGen's catalog (22.6 s of a 30 s track, started with the product), plus the same effects as `promo/`. Measure after a render.
- No render yet.
- The psql lines are psql's known wording; compare with a real run.

## Weakest shots
- **Captions cross the real sidebar divider** at x=282 (0.667 scale) or x=424 (1.0 scale): a thin line behind the text. Fix: left-pad the caption past the divider per camera, or shorten the caption.
- **The "Groups, in one click." shot** shows the header buttons large but without the group names (cropped for size); it reads as buttons, not as groups.
- **The 0.3 s dark dip** at 7.4 s (terminal becomes the app).
- The undo flash shows the whole window small, with the toast at its corner.
