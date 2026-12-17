# Jonglage · Print list

Choose one format per part. Each individual file contains **one copy** in print orientation. Use millimetres at 100% scale for STL. The 3MFs contain geometry only. Select the P1S and your filament profile in Bambu Studio.

Quantities apply to the indicated group. Dimensions are X × Y × Z in mm per copy. The volume column gives the solid geometry per copy, before slicing.

## One phone

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **phone**<br>Flat base down. One piece, no assembly. | 1 | 126 × 106 × 56 | 66.39 | [3MF](3mf/phone.3mf) · [STL](stl/phone.stl) |

## Tablet · choose one fit

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **tab-s9-fe**<br>For 6.5 mm total thickness. Slide in along the selected tilt. | 1 | 132 × 110 × 100 | 202.88 | [3MF](3mf/tab-s9-fe.3mf) · [STL](stl/tab-s9-fe.stl) |
| **tab-s9-fe-9mm**<br>For 9 mm total thickness. Slide in along the selected tilt. | 1 | 138 × 110 × 107.5 | 215.78 | [3MF](3mf/tab-s9-fe-9mm.3mf) · [STL](stl/tab-s9-fe-9mm.stl) |
| **tab-s9-fe-11mm**<br>For 11 mm total thickness. Slide in along the selected tilt. | 1 | 142 × 110 × 113.5 | 225.03 | [3MF](3mf/tab-s9-fe-11mm.3mf) · [STL](stl/tab-s9-fe-11mm.stl) |

## Digital checks

All 4 pairs passed. Both files were read back and matched the same indexed geometry after welding identical STL coordinates. Each copy had one connected shell, opposite edge pairs, a single fan around each vertex, nonzero triangle areas, positive signed volume, CAD dimensions and volume within tolerance, and a flat contact area at Z = 0.

Each part was checked individually at the centre of a 256 × 256 mm bed, with a 250 mm height limit and a conservative 25 × 35 mm front-left exclusion. The [Bambu Studio P1S 0.4 mm profile](https://raw.githubusercontent.com/bambulab/BambuStudio/master/resources/profiles/BBL/machine/Bambu%20Lab%20P1S%200.4%20nozzle.json) specifies an 18 × 28 mm exclusion.

The checks cover mesh topology and placement. They cannot rule out every self-intersection or predict printed tolerances and strength. Slice each part and inspect the preview including brims, supports and any extra copies before printing.
