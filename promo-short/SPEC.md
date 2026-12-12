# SPEC: "Why can't I just keep my tunnels up?" (30 s, problem-led)

```text
GOAL:    A viewer who has babysat tunnels recognises three of their problems, sees the app answer each,
         and leaves knowing Tunwarden does a lot more than that.
OUTPUT:  HyperFrames, 1920 x 1080, 30 fps, landscape.   TIME: 30 s x 30 = 900 frames.
```

## Shape (three acts)
| Act | Time | What |
| --- | --- | --- |
| The old way (scene `old`) | 0-7.4 s | 1. "It died. Nobody told you." (psql refused; the terminal that held the tunnel just ended) 2. "Login expired. Four tunnels gone." (the same error in four terminals) 3. "Which one is prod?" (two identical terminals; the cursor cannot tell) |
| The answers (scene `app`) | 7.4-21.6 s | The real app, one caption each in its empty lower area: "It reconnects by itself." / "One login brings them back." / "Production asks first." / "Groups, in one click." |
| And more (scene `more`) | 21.6-30 s | Five 0.6 s flashes of real UI (⌘K, Pin, Undo, Filter, Light & dark), "And a lot more.", the end card (red lamp to green, "Keeps your tunnels running.", `github.com/Om-jannu/tunwarden`) |

## LOOK
- Old way: stone `#56627a` ground, `#12171e` terminals (radius 14, shadow 0/18/40 at 35%), JetBrains Mono 28 px on a 36 px line, errors in `#f0645a`, titles Inter 700 64 px in paper `#f6f5f1`.
- Answers: the app's own dark ground, full-bleed real screenshots (0.667 whole, 1.0 for rows and banner), captions Inter 700 72 px `#e7e5dd` at y 900.
- And more: flashes full-bleed; "And a lot more." Inter 700 144 px on paper `#f6f5f1`, ink `#1d2420`; end card as in `promo/` (mark 288 px, wordmark 120 px, tagline 44 px, CTA mono 40 px).

## SOUND
Near silence in the old way (typing ticks, one whoosh as the terminal becomes the app). The music (a 22.6 s run of a steady minimal groove) enters with the product at 7.4 s, peaks at 23.2 s on the flashes, and fades under the CTA. Click on each cursor click, a pop per row going green, a riser into the green rows, five soft pops on the flashes, one click on the lamp. No voiceover.

## Facts on screen
Product UI is the app's own front end (0.2.0) on its sample data; hosts and the four tunnel names are made up. `psql: error: connection to server at "127.0.0.1", port 5433 failed: Connection refused` and "Is the server running on that host and accepting TCP/IP connections?" are psql's wording. Nothing is claimed about speed, counts or time saved.

## BANNED (as in `promo/SPEC.md`), plus
- a feature list or a row of three cards: every feature is one real action with a real result;
- a drawn imitation of the UI; "and many more" as a bulleted list.
