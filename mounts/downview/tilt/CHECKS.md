# Downview Tilt · CAD checks

Positive angles are measured from straight down. Distances are mm unless specified. See [PARTS.md](PARTS.md) for per-file mesh checks and bed dimensions.

- 1644 horizontal sections at 0.20 mm centres. Each new island overlaps the preceding section. Inspect bridges in the slicer, especially the screw seats and horizontal holes.
- 5371 solid intersection checks with a 0.0001 mm³ numerical volume threshold. All eight phone envelope extremes were checked with pads, a 36 × 35 × 6 camera island, spacers, tray, lid and M4 hardware. Example bump to tray gap 3.5. End bar fit also checked at every whole mm length.
- M4 × 40 cap heads Ø7 × 4, Ø9 × 0.8 washers, Ø8.1 × 5 nut envelopes. M5 × 55 cap heads Ø8.5 × 5, Ø12 × 1.2 washers, Ø9.25 × 5 nut envelopes. Tested local tool diameters 6 / 11.5 for M4 and 7 / 13 for M5. Pivot and index seats checked at every setting.
- Tilted shell, brackets and closure hardware swept at 1° steps from 25° through 65°. Closest frame gap 0.50 at the sleeve ends. Height above bench 25.9 to 156.2 across that sweep. Frame alone is 149 high. Nominal fit leaves limited clearance for warp.
- Optical check through tray alone with a 3 mm pupil at x = 8–46 and lateral ±36, z = 7. A 50° half-angle leaves just 0.16 theoretical margin at the worst corner. Check the real lens and case.

## Sightline at a low test edge

The front of both feet is flush with a 40 thick test board. The camera corner is at the raised long edge. A central 1° cone cleared the frame and board at all settings at the eight corners of the lens range x = 10–44 from the short end, 10–35 toward play from the centreline and 1–7 above the underside. The fourth column is the minimum outward distance of the centre ray past the edge at bench level.

| From down | Below horizontal | Reach at 2 m drop | Edge margin | Stand | Board |
|---|---|---|---|---|---|
| 25° | 65° | 0.93 m | 15.8 | clear | clear |
| 35° | 55° | 1.40 m | 41.0 | clear | clear |
| 45° | 45° | 2.00 m | 74.3 | clear | clear |
| 55° | 35° | 2.86 m | 122.8 | clear | clear |
| 65° | 25° | 4.29 m | 205.5 | clear | clear |

The final two columns test a sample 70° × 50° rectangular field at x = 13, 26 toward play and 1 above the underside. A crop means part of the frame is obscured, even with its centre clear. Actual lenses, head position, panel geometry and outer enclosure change the result.

These calculations do not validate grip, stability, sag, impact, sliced toolpaths, strength or overhead use. No physical tests or hardware approval.
