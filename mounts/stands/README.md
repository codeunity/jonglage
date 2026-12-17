# Jonglage tabletop stands

Each stand prints in one piece, flat side down. No fasteners, supports, assembly or counterweights. Keep the entire footprint on a rigid, low, level surface away from ball strikes. These are open stands for supervised use. Never place them overhead or on a suspended panel.

[Interactive seating guide](Guide.html) · [STL alternatives and dimensions](PARTS.md) · [Tablet checks](TABLET.md) · [Phone checks](PHONE.md)

## Which 3MF to open

| Device in landscape | Total thickness at the lower edge | File |
|---|---|---|
| Galaxy Tab S9 FE 10.9″, bare | 6.5 mm | [tab-s9-fe.3mf](3mf/tab-s9-fe.3mf) |
| Same tablet in a thin, flat case | 8.5–9.0 mm | [tab-s9-fe-9mm.3mf](3mf/tab-s9-fe-9mm.3mf) |
| Same tablet in a thicker, flat case | 10.5–11.0 mm | [tab-s9-fe-11mm.3mf](3mf/tab-s9-fe-11mm.3mf) |
| Offset phone stand with placement arrows | 7–15 mm | [phone.3mf](3mf/phone.3mf) |

The [Samsung Galaxy Tab S9 FE Wi-Fi specifications](https://www.samsung.com/uk/business/tablets/galaxy-tab-s/galaxy-tab-s9-fe-wifi-silver-128gb-sm-x510nzsaeub/) give 254.3 × 165.8 × 6.5 mm and 523 g. This is the standard FE. The FE+ is outside the design. Remove the S Pen and any folding cover before seating. Measure both contact areas including any raised case lips. For thicknesses outside these fits, remove the case and use the bare design or generate a measured variant. Keep scale at 100%.

## Tablet

![Tablet stand in landscape](images/seated.png)

1. Select the same number on both rails. The two arrowheads point at the mouths of the grooves. The numbers give nominal tilt from vertical. The 10° groove is nearest the tall supports.
2. Hold the tablet at that angle, resting its face lightly against both rounded backrests. Slide its bottom edge down along the tilt into the recesses **under the two matching hooks**. Stop if it catches. Never push straight down or bend the hooks.
3. The lower edge should rest on both sloped floors. The hooks overlap the face by about 14 mm along the tilt and may cover a little of the display. They can catch an outward slip without continuously squeezing the glass. Check that the device sits level, the buttons are free and the backrests avoid the camera. Lift along the same tilt to remove it.
4. For a downward shot put the rear cameras on the side touching the tall supports. Turn the device over so the screen touches the supports for upward shots. Keep the lens high and check the actual recording for the base or table.

The taller braced supports take the main reaction above the tablet midpoint. Each rail is 22 mm wide. The narrowest nominal opening leaves 1 mm total clearance at the named thickness. Printed tolerances, a rounded case edge or a flexible cover can change the fit. First try a similarly sized dummy over a padded area. Support the actual tablet with both hands until you have checked the fit. Stop for rocking, cracks, peeling layers, snagging, or sharp pressure on glass. The stand has no side lock and can release a device if it is knocked or pulled. No physical load test or safety rating.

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

Run `npm ci` in this folder with Node 24. `npm test` checks the CAD and compares the committed meshes against it. `npm run build` regenerates files, reports, renderings and the local interactive guide. The thickness parameters in `build.mjs` are in mm. Keep 6.5 first for the guide. Add a measured value between 6.5 and 12 to generate another fit. Stop if any geometry check fails. The renders show the bare design.
