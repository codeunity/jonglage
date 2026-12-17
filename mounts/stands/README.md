# Jonglage tabletop stands

Each stand prints in one piece, flat side down. No fasteners, supports, assembly or counterweights. Keep the entire footprint on a rigid, low, level surface away from ball strikes. These are open stands for supervised use. Never place them overhead or on a suspended panel.

[Interactive seating guide](Guide.html) · [STL alternatives and dimensions](PARTS.md) · [Tablet checks](TABLET.md) · [Phone checks](PHONE.md)

## Which 3MF to open

| Device in landscape | Total thickness at the lower edge | File |
|---|---|---|
| Galaxy Tab S9 FE 10.9″, bare or in a flat case | 6.5–11 mm | [tablet-universal.3mf](3mf/tablet-universal.3mf) |
| Offset phone stand with placement arrows | 7–15 mm | [phone.3mf](3mf/phone.3mf) |

The [Samsung Galaxy Tab S9 FE Wi-Fi specifications](https://www.samsung.com/uk/business/tablets/galaxy-tab-s/galaxy-tab-s9-fe-wifi-silver-128gb-sm-x510nzsaeub/) give 254.3 × 165.8 × 6.5 mm and 523 g. This is the standard FE. The FE+ is outside the design. Remove the S Pen and any folding cover before seating. Measure both contact areas including any raised case lips. If the total thickness is above 11 mm, remove the case. The same print accepts the bare tablet. Keep scale at 100%.

## Tablet

Print **one** [tablet-universal.3mf](3mf/tablet-universal.3mf) at 100%. The 139 × 110 × 119 mm stand needs no inserts. Each pair of tapered grooves accepts different thicknesses. The bare tablet settles farther in. A case brings the edge higher up the same ramp. Across the sampled fits the tilt differed by up to 1.2° from the marking.

![Tablet stand in landscape](images/seated.png)

1. Select the same number on both rails. The two arrowheads point at the mouths of the grooves. The numbers give nominal tilt from vertical. The 10° groove is nearest the tall supports.
2. Hold the tablet at that angle, resting its face lightly against both rounded backrests. Slide its bottom edge down along the tilt into the recesses **under the two matching hooks**. Stop if it catches. Never push straight down or bend the hooks.
3. Let the lower edge settle between each hook and its opposing ramp. A gap at the bottom of the V is expected. Both sides of the groove bear against the lower edge. The hooks may cover a little of the display. Check that the device sits level, the buttons are free and the backrests avoid the camera. Lift along the same tilt to remove it.
4. For a downward shot put the rear cameras on the side touching the tall supports. Turn the device over so the screen touches the supports for upward shots. Keep the lens high and check the actual recording for the base or table.

The taller braced supports take the main reaction above the tablet midpoint. Each rail is 22 mm wide. The model assumes a uniformly thick, rigid tablet or case. Avoid folded flaps, uneven bumpers, raised screen protectors at the contact points and soft covers that can deform or get stuck. Printed tolerances, a rounded case edge or a flexible cover can change the fit. First try a similarly sized dummy over a padded area. Support the actual tablet with both hands until you have checked the fit. Stop for rocking, cracks, peeling layers, snagging, or sharp pressure on glass. The stand has no side lock and can release a device if it is knocked or pulled. No physical load test or safety rating.

## Phone

![Phone stand with arrow pairs](images/phone.png)

On the original print and this revision, place the phone on the **upright side of the selected raised lip**. The bottom edge belongs in the valley toward the tall backrest. The revised print adds arrows in the centre channel without changing the bearing surfaces. Centre the phone over the selected group of numbers. Keep the rear cameras at the upper right as seen from the back. The tested body samples cover 140–180 × 65–89 × 7–15 mm. Check buttons, camera and case separately.

## Bambu Studio · P1S

The 3MFs contain geometry only. Select the actual installed plate and regular PLA. Keep the wide base flat. Use 0.20 mm Standard with a 0.4 mm nozzle.

| Einstellung | Tablet | Handy |
|---|---|---|
| Schichthöhe / Höhe der ersten Schicht | 0,20 / 0,20 mm | 0,20 / 0,20 mm |
| Stärke → Wandlinien | 5 | 3 |
| Obere / untere Schalenschichten | 5 / 5 | 4 / 4 |
| Dicke der oberen / unteren Schale | 1,0 / 1,0 mm | 0,8 / 0,8 mm |
| Fülldichte / Füllmuster | 20 % Gyroid | 15 % Gyroid |
| Stützstrukturen aktivieren | Aus | Aus |
| Randtyp | Kein Rand | Kein Rand |
| Automatische Bettnivellierung | Ein | Ein |

Use **Druckplatte slicen** and check **Vorschau** for continuous walls and clean, empty grooves. Inspect the first layer. After cooling, deburr and clean all contact areas. Check the hook undersides for sagging. Do not force a tight fit.

## Rebuild

Run `npm ci` in this folder with Node 24. `npm test` checks the CAD and compares the committed meshes against it. `npm run build` regenerates files, reports, renderings and the local interactive guide. The nominal angles and groove dimensions are in `tablet.mjs`. The guide illustrates seating with a 1.5 mm corner radius. Stop if any geometry check fails.
