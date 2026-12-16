# Downview Tilt V2 · CAD checks

0° is horizontal. Negative angles look down, positive angles look up. Distances are in mm. See [PARTS.md](PARTS.md) for per-file mesh checks and bed dimensions. The two grouped plates were also re-read and tested for unchanged meshes, transforms, bed bounds and separation.

- 1789 horizontal sections at 0.20 mm centres. Each new island overlaps the preceding section. Inspect bridges in the slicer, especially the screw seats and horizontal holes.
- 6545 solid intersection checks with a 0.0001 mm³ numerical volume threshold. All eight phone envelope extremes and the Galaxy S20 FE 5G body envelope were checked with pads, a generic 36 × 35 × 6 camera island, spacers, tray, lid and M4 hardware. Actual button and camera locations remain unverified. Example bump to tray gap 3.5. End bar fit also checked at every whole mm length.
- All eight rigid S20 FE backing pieces fit within their modelled pad envelopes and leave at least 2.14 mm to the nominal bare phone for soft material and adhesive.
- M4 × 40 cap heads Ø7 × 4, Ø9 × 0.8 washers, Ø8.1 × 5 nut envelopes. M5 × 55 cap heads Ø8.5 × 5, Ø12 × 1.2 washers, Ø9.25 × 5 nut envelopes. Tested local tool diameters 6 / 11.5 for M4 and 7 / 13 for M5. Pivot and index seats checked at every setting.
- Tilted shell, brackets and closure hardware swept at 1° steps from −90° through +45°. Closest frame gap 0.50 at the sleeve ends. Height above bench 25.9 to 185.2 across that sweep. The stand alone is about 154 high. Nominal fit leaves limited clearance for warp.
- Optical check through tray alone with a 3 mm pupil at x = 8–46 and lateral ±36, z = 7. A 50° half-angle leaves just 0.16 theoretical margin at the worst corner. Check the real lens and case.

## Sightline at a low test edge

The feet are flush with a 40 thick test board. A central 1° cone cleared the frame at all settings at the eight corners of the lens range x = 10–44 from the short end, 10–35 toward play from the centreline and 1–7 above the underside. The centre also clears the board except at −90°, which needs an opening beneath the lens. The third column is the smallest calculated outward distance of a downward centre ray past the edge at bench level. Level and upward rays do not meet that plane.

| Elevation | From down | Edge margin | Stand | Board |
|---|---|---|---|---|
| -90° | 0° | -31.0 | crop | crop |
| -65° | 25° | 16.8 | clear | clear |
| -55° | 35° | 42.0 | clear | clear |
| -45° | 45° | 75.3 | clear | clear |
| -35° | 55° | 123.8 | clear | clear |
| -25° | 65° | 206.5 | clear | clear |
| -15° | 75° | 392.0 | clear | clear |
| 0° | 90° | — | clear | clear |
| 15° | 105° | — | clear | clear |
| 30° | 120° | — | clear | clear |
| 45° | 135° | — | clear | clear |

The final two columns test a sample 70° × 50° rectangular field at x = 13, 26 toward play and 1 above the underside. A crop means part of the frame is obscured, even with its centre clear. Actual lenses, head position, panel geometry and outer enclosure change the result.

These calculations do not validate grip, stability, sag, impact, sliced toolpaths, strength or overhead use. No physical tests or hardware approval.
