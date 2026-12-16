# Jonglage · Print list

Choose one format per part. Each individual file contains **one copy** in print orientation. Use millimetres at 100% scale for STL. The 3MFs contain geometry only. Select the P1S and your filament profile in Bambu Studio.

Quantities apply to the indicated group. Dimensions are X × Y × Z in mm per copy. The volume column gives the solid geometry per copy, before slicing.

## Tilt conversion · bench only

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **index-stand-v2**<br>11 stops. Crown notch marks level. Rear crossbar faces away from play. | 1 | 236 × 146 × 153.92 | 389.98 | [3MF](3mf/index-stand-v2.3mf) · [STL](stl/index-stand-v2.stl) |
| **arm-left**<br>Left when viewed from play. Sleeves outwards. | 1 | 31.5 × 120 × 34.5 | 41.39 | [3MF](3mf/arm-left.3mf) · [STL](stl/arm-left.stl) |
| **arm-right**<br>Right when viewed from play. Sleeves outwards. | 1 | 31.5 × 120 × 34.5 | 41.39 | [3MF](3mf/arm-right.3mf) · [STL](stl/arm-right.stl) |
| **arm-test**<br>10 mm dummy arm for trial wall and cap only. | 1 | 14 × 16 × 10 | 2.07 | [3MF](3mf/arm-test.3mf) · [STL](stl/arm-test.stl) |
| **pin-test**<br>Test an M5 screw in both holes before the full frame. | 1 | 43 × 22 × 34.5 | 13.43 | [3MF](3mf/pin-test.3mf) · [STL](stl/pin-test.stl) |

## Per handset

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **tray**<br>Camera end has the large open bay. Counterbores face the bed. | 1 | 208 × 120 × 24 | 237.54 | [3MF](3mf/tray.3mf) · [STL](stl/tray.stl) |
| **lid**<br>Two screen bridges and a closed tail. | 1 | 208 × 120 × 5 | 72.28 | [3MF](3mf/lid.3mf) · [STL](stl/lid.stl) |

## One optional spacer per file

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **tail-spacer**<br>Optional. Quantity 0–4 from the sizing table. | 1 | 10 × 93.2 × 18 | 16.75 | [3MF](3mf/tail-spacer.3mf) · [STL](stl/tail-spacer.stl) |

## Hardware check only

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **trial-wall**<br>Bolt check, lower piece. | 1 | 32 × 16 × 24 | 10.14 | [3MF](3mf/trial-wall.3mf) · [STL](stl/trial-wall.stl) |
| **trial-cap**<br>Bolt check, upper piece. | 1 | 32 × 16 × 5 | 2.47 | [3MF](3mf/trial-cap.3mf) · [STL](stl/trial-cap.stl) |

## Optional backing for Galaxy S20 FE 5G without case · add soft facing

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **fe-side**<br>Wider backing behind side foam. 7.6 mm thick. | 4 | 14 × 8 × 7.6 | 0.85 | [3MF](3mf/fe-side.3mf) · [STL](stl/fe-side.stl) |
| **fe-lid**<br>Narrower backing under lid. 6.4 mm thick. | 4 | 12 × 6 × 6.4 | 0.46 | [3MF](3mf/fe-lid.3mf) · [STL](stl/fe-lid.stl) |

## Digital checks

All 12 pairs passed. Both files were read back and matched the same indexed geometry after welding identical STL coordinates. Each copy had one connected shell, opposite edge pairs, a single fan around each vertex, nonzero triangle areas, positive signed volume, CAD dimensions and volume within tolerance, and a flat contact area at Z = 0.

Each part was checked individually at the centre of a 256 × 256 mm bed, with a 250 mm height limit and a conservative 25 × 35 mm front-left exclusion. The [Bambu Studio P1S 0.4 mm profile](https://raw.githubusercontent.com/bambulab/BambuStudio/master/resources/profiles/BBL/machine/Bambu%20Lab%20P1S%200.4%20nozzle.json) specifies an 18 × 28 mm exclusion.

The checks cover mesh topology and placement. They cannot rule out every self-intersection or predict printed tolerances and strength. Slice each part and inspect the preview including brims, supports and any extra copies before printing.
