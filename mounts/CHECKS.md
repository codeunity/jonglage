# Jonglage · Digital verification

Rebuild with `npm test`. See [PARTS.md](PARTS.md) for individual file readback and bed checks. All lengths are mm. Positive angles aim the rear camera up.

## Passed on the nominal model

- Floor gauge section heights 4, 6, 8, 10 and 12 mm measured at the centre of each 20 mm step.
- 3295 horizontal sections across 15 parts, sampled at 0.20 layer centres. Every section had area and each new island overlapped material on the preceding section. This is a geometric test. It does not generate toolpaths, test overhang quality or validate bridge spans.
- 11941 pairwise solid intersection checks with a 0.0001 mm³ numerical volume threshold. Contacting faces are allowed. Dimensions and fasteners are nominal.
- Length 136–180 at 1 mm steps. Both jaw bodies, slots, Ø4 shafts, Ø7 × 4 heads, Ø9 washers, circumscribed nuts and Ø11 socket / Ø6 driver access before loading.
- All eight size extremes of the rectangular phone, including liners and two 10 wide × 1.5 thick wrap envelopes centred at ±max(23, L/2 − 53). Each case included one example 35 × 34 × 4 rear island centred 21 from one end and 19 from the top. Minimum island-to-mount gap 1.50. Actual lenses, field of view and buttons need checking.
- Padded cheek pairs at 8°, 16°, 24° for symmetric flange gaps 18–66 every 4. Includes four Ø5 shafts, Ø8.5 × 5 heads, Ø15 × 1.2 washers, nut envelopes, Ø13 socket and Ø7 driver access before the phone is fitted.
- Tilt -20° to +30° at 1° steps for both length limits at maximum height and thickness. Checked both bases, Ø6 through bolt, Ø18 outer washers, Ø20 friction disc and head/nut. Ø16 socket and Ø8 driver checked at zero tilt.
- Minimum moving assembly height above deck 25.28 vs 6.20 maximum saddle fastener height. Minimum post gap 2.00 including the space occupied by the 2 mm friction disc. Minimum moving-part gap to an assumed vertical sofa plane 36 behind pivot 23.00.
- At the example upper position the cage has 51.67 lip and 27.80 rear margins. Box dimensions cross-checked against 361 pitch/yaw combinations. See [UPPER.md](UPPER.md) for assumptions.

## Uncompressed pad-to-pad opening

Depth is measured vertically below the underside of the bridge. These ranges correspond to the same 18–66 flange separation at each depth. Pick one gap that fits all depths. A 5 mm liner is measured perpendicular to each face. Edges of the liner are idealised as continuing planes.

| Cheek | At 22 | At 62 | At 102 |
|---|---|---|---|
| 8° | 11.8–59.8 | 23.1–71.1 | 34.3–82.3 |
| 16° | 15.6–63.6 | 38.6–86.6 | 61.5–109.5 |
| 24° | 19.5–67.5 | 55.1–103.1 | 90.8–138.8 |

## Limits

The model omits thread forms, soft-part compression, extra strap overlap and surface imperfections. Tool cylinders represent local working space. It cannot certify insertion paths for every tool, real post-print clearances, real upholstery shape, button placement, stability, friction, creep, vibration, heat, impacts or safe working load. The upper mount is a hardware brief and fit gauge only. No slicing, physical printing, load tests or installation have been performed.
