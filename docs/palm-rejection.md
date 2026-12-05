# Palm rejection

Ed: "very easy to catch the trackpad with my palm and change params 1 and 4 when
pressing keys". The trackpad is absolute: a touch on a strip sets that param at once,
so a resting palm is a param change. This is the analysis behind the filter in
`crates/oqo/src/palm.rs` (`--palm <mode>`).

Data: Ed's 16 live logs (`scratch/oqo-*.jsonl`), 778 contacts (one contact = one finger
id from touch-down to lift). Reproduce: `python3 scripts/palm_analysis.py` (statistics) and
`just palm scratch/oqo-*.jsonl` (the mode table below).

## What a palm looks like

- **Contact length at touch-down (`major`, mm) is bimodal.** Away from the edges (541
  contacts): 7 mm 291, 8 mm 182, 9 mm 23 (fingers: 496 of 541), 10-11 mm 14, 12+ mm 31.
  At the edges (x < 0.03 or > 0.97, 237 contacts): 12+ mm for 207 of them. Palms are
  12-18 mm; the gap at 10-11 mm holds 3% of contacts.
- **Where.** 229 of 778 contacts start in the leftmost 5% of the pad, 195 of them at
  x < 0.005 (the reported position clamps at 0), y 0.2-0.4: the heel of the left hand resting
  on the pad's lower-left corner while it plays keys. That is strip 1. Right-edge contacts
  are rarer (16), strip 4. Zone counts: strip 1 339 contacts, 2 175, 3 194, 4 70.
- **Time.** Duration and pressure do not separate them (median 557 ms vs 492; palms are
  often light: 25% have max pressure < 5). **Key timing is a weak signal:** a
  note key was pressed during 17% of palm contacts vs 2% of finger contacts, but only
  10% of palms start within 300 ms after a key (the palm is usually already resting, and
  it shifts when the hand moves to type).
- **Growth.** 18 contacts start finger-sized and grow past 11 mm (hard presses; real drags
  peak at 14.5 mm, two palms landing on top reach 23-40 mm). Only >= 16 mm later in a contact
  is treated as a palm landing.

## Modes (`--palm`, default `auto`)

| mode | rule |
|---|---|
| `off` | no filter (behaviour before this pass) |
| `size` | `major` >= 11 mm at touch-down, or >= 16 mm at any later frame |
| `edge` | touch-down within 0.03 of the left/right edge |
| `keys` | touch-down within 150 ms after a note key press |
| `travel` | a contact does nothing until it has travelled 0.04 of the pad (taps never act) |
| `auto` | `size`, plus edge contacts that are even slightly wide (>= 9.5 mm) |

A rejected contact stays rejected until it lifts (no flicker), and the screen draws it as
a small dim ring so you can see what the filter did. When a touch is accepted the strip
works exactly as before (absolute strips jump to the finger). In `travel` mode that
happens when the finger has moved enough, at the finger's position then.

## Results on Ed's logs

`oqo palm scratch/oqo-*.jsonl` (783 contacts incl. the cut-off tail of a crashed log).
"palm" and "drag" are labelled from the touch data, not from any mode: palm = >= 11 mm at
touch-down or >= 16 mm later (244); real drag = small, not at the edge, travels >= 0.15 of
the pad for >= 150 ms (334). `size`'s palm column is therefore true by construction; the
independent check is `edge` (position only), which catches 217 of the same 244.

```
mode    contacts rejected   palms   palms caught     drags lost    strip1/4 live strip1/4 writes
off          783        0     244        0/244          0/334         412/412            46933
size         783      244     244      244/244          0/334         177/412            26188
edge         783      238     244      217/244          0/334         174/412            24142
keys         783       18     244       17/244          0/334         395/412            46199
travel       783      191     244       95/244          0/334         294/412            43244
auto         783      249     244      244/244          0/334         172/412            26038
```

"strip1/4 live" = contacts that began on strip 1 or 4 and were let through (412 began
there, over half of all contacts). "writes" = parameter writes to those strips
(frames where all fingers are in the outer quarters): 46933 → 26038 with `auto`, so
about 45% fewer writes on params 1 and 4, all of them the palm's.

Why `auto`: `size` and `edge` agree on where the palms are; `auto` is `size` plus the
5 edge contacts of 9.5-11 mm that `size` lets in; and it keeps the 16 slim fingers that
`edge` would reject at the edge (5 of them are real drags of >= 1 s and travel >= 0.4). `keys` is almost useless here (17 of 244) and would block playing
while tweaking; `travel` loses the tap-to-set gesture and still lets 149 palms through
(they drift). Both stay as options.

## What it cannot catch

- A palm narrower than 11 mm at touch-down and not at the edge (the 14 interior contacts
  at 10-11 mm are ambiguous; they are let through).
- Ed's thumb or a deliberately flat finger >= 11 mm at touch-down: 4 long contacts in the logs
  (>= 11 mm, travel >= 0.7 pad heights) look like drags with a big finger; `auto`
  rejects them. If that feels wrong, `--palm edge` is the alternative.
- The log has no ground truth. Ed's feel decides the thresholds (`PALM_MM`, `EDGE`).
