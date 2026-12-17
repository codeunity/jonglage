# Jonglage · Print list

Choose one format per part. Each individual file contains **one copy** in print orientation. Use millimetres at 100% scale for STL. The 3MFs contain geometry only. Select the P1S and your filament profile in Bambu Studio.

Quantities apply to the indicated group. Dimensions are X × Y × Z in mm per copy. The volume column gives the solid geometry per copy, before slicing.

## One phone

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **phone**<br>Flat base down. One piece, no assembly. | 1 | 126 × 106 × 56 | 66.39 | [3MF](3mf/phone.3mf) · [STL](stl/phone.stl) |

## Tablet

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **tablet-universal**<br>One tapered stand for 6.5–11 mm total thickness. Slide in along the selected tilt. | 1 | 139 × 110 × 119 | 235.84 | [3MF](3mf/tablet-universal.3mf) · [STL](stl/tablet-universal.stl) |

## Digital checks

All 2 pairs passed. Both files were read back and matched the same indexed geometry after welding identical STL coordinates. Each copy had one connected shell, opposite edge pairs, a single fan around each vertex, nonzero triangle areas, positive signed volume, CAD dimensions and volume within tolerance, and a flat contact area at Z = 0.

Each part was checked individually at the centre of a 256 × 256 mm bed, with a 250 mm height limit and a conservative 25 × 35 mm front-left exclusion. The [Bambu Studio P1S 0.4 mm profile](https://raw.githubusercontent.com/bambulab/BambuStudio/master/resources/profiles/BBL/machine/Bambu%20Lab%20P1S%200.4%20nozzle.json) specifies an 18 × 28 mm exclusion.

The checks cover mesh topology and placement. They cannot rule out every self-intersection or predict printed tolerances and strength. Slice each part and inspect the preview including brims, supports and any extra copies before printing.
