# Phone stand verification

[Mesh and bed report](PARTS.md). 280 nonempty layers sampled every 0.20 mm, with no unsupported islands. Each layer above the first falls within 0.15 mm horizontally of material in the preceding layer. Slice again in Studio.

| Seat | Bodies | S20 FE | Sample angles | View down / up |
|---|---|---|---|---|
| 1 | 33 | 10.0° | 10.0–10.0° | clear / clear |
| 2 | 33 | 20.0° | 20.0–20.0° | clear / clear |
| 3 | 33 | 30.0° | 30.0–30.0° | clear / clear |
| 4 | 33 | 40.0° | 40.0–40.0° | clear / clear |
| 5 | 33 | 50.0° | 50.0–50.0° | clear / clear |

All 165 vertical insertion sweeps clear in this rigid model. Checked rectangular bodies 140 and 180 mm long, widths 65, 77 and 89 mm, thicknesses 7, 9, 10.5, 12 and 15 mm, plus nominal Pixel 5, S20 FE and iPhone 16 Pro Max body sizes. The angle calculations assume flat phone faces fully seated at the indicated corner. Each of the two seat faces has at least 3.40 mm nominal contact length available. Both directions also cleared a separate insertion sweep for a 6 mm camera projection covering 36 × 50 mm in the upper-right corner as seen from the back.

## What the camera sees

For each seat and direction, we checked the full 80° horizontal × 65° vertical rectilinear field against the stand. The solid swept view extends 205 mm, covering the whole base. Lens centres span 52–89 mm above the low edge along the phone face, 44–90 mm from the phone midpoint toward the upper right as viewed from the back. Each phone is centred on the selected group of grooves. Origins start flush on the backrest side when aiming down and 7 mm out on the opposite side when aiming up. A lens projecting farther along the same axis sees a subset of the tested region within reach of the stand. Also checked a 70° × 50° field, 13 mm from the high and side edges and 3 mm proud on an S20 FE sized body. These are geometric assumptions. No physical camera measurement, phone specification for field of view, stabilisation, lens switching, tabletop or other scenery is included.

At each angle the simulated phone slides outward at constant pitch to within 0.05 mm of the new lip without interference. At 0.65 mm past the lip plane both rails block the simulated body at 0, 1 and 2 mm of additional vertical lift. At 3.5 mm lift that same position clears. These are geometry checks, not a required lift distance for all possible motions. The test does not model an impact, rotation, elastic deflection, lateral travel or rolling over a rounded corner.

The phone alone, with centre of mass at the geometric centre, projects at least 8.5 mm inside a conservative support polygon beneath the selected grooves. The corners of each polygon were verified against the bottom of the mesh. For each tilted case we found positive contact reactions satisfying two-dimensional equilibrium on the sloped bottom and side of the recess and on the rounded backrest, without requiring friction. Allowed a 1.2 mm exclusion at phone corners for the reaction points. For some bodies the upper or lower reaction approaches zero, so small changes in geometry or weight distribution may cause rocking. These checks assume sharp phone edges, no button interference and a rigid level table. They exclude vibration, edge radii, printer tolerances, cables, impacts, sliding and off-centre devices. The earlier phone print worked for its owner. This revision adds engraved placement arrows. No load test or safety rating.
