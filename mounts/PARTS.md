# Jonglage · Print list

Optional combined plates · [Six small fit samples](plates/first-checks.3mf) and [one complete holder](plates/shared-holder.3mf). Use these in place of the matching individual prints. Bases and upper gauge are separate.

Choose one format per part. Each individual file contains **one copy** in print orientation. Use millimetres at 100% scale for STL. The 3MFs contain geometry only. Select the P1S and your filament profile in Bambu Studio.

Quantities apply to the indicated group. Dimensions are X × Y × Z in mm per copy. The volume column gives the solid geometry per copy, before slicing.

## Shared holder · one set per phone on either low base

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **jaw-right**<br>Right when looking at the rear cameras. Shelf on bed. | 1 | 71 × 32 × 32 | 25.66 | [3MF](3mf/jaw-right.3mf) · [STL](stl/jaw-right.stl) |
| **jaw-left**<br>Left when looking at the rear cameras. Shelf on bed. | 1 | 71 × 32 × 32 | 25.66 | [3MF](3mf/jaw-left.3mf) · [STL](stl/jaw-left.stl) |
| **tilt-rail**<br>Place the large flat slotted face on the bed. | 1 | 146 × 26 × 42 | 35.65 | [3MF](3mf/tilt-rail.3mf) · [STL](stl/tilt-rail.stl) |

## Floor · one piece

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **floor-sled**<br>4 mm tongue toward the sofa. Pivot faces the room side of the tongue. | 1 | 148 × 212 × 80 | 163.60 | [3MF](3mf/floor-sled.3mf) · [STL](stl/floor-sled.stl) |

## Couch · bridge and ONE matching pair of cheeks

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **saddle-bridge**<br>Centre over the seam. The longer half points towards play. | 1 | 114 × 154 × 84 | 173.34 | [3MF](3mf/saddle-bridge.3mf) · [STL](stl/saddle-bridge.stl) |
| **cheek-8**<br>8° wall with tie slot. Print only the selected slope. | 2 | 121 × 40 × 104 | 109.22 | [3MF](3mf/cheek-8.3mf) · [STL](stl/cheek-8.stl) |
| **cheek-16**<br>16° wall with tie slot. Print only the selected slope. | 2 | 121 × 40 × 104 | 109.22 | [3MF](3mf/cheek-16.3mf) · [STL](stl/cheek-16.stl) |
| **cheek-24**<br>24° wall with tie slot. Print only the selected slope. | 2 | 121 × 56.91 × 104 | 109.22 | [3MF](3mf/cheek-24.3mf) · [STL](stl/cheek-24.stl) |

## Small test prints · choose as needed

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **slope-8**<br>Thin 8° profile. Compare with upholstery. | 1 | 121 × 40 × 3 | 3.20 | [3MF](3mf/slope-8.3mf) · [STL](stl/slope-8.stl) |
| **slope-16**<br>Thin 16° profile. Compare with upholstery. | 1 | 121 × 40 × 3 | 3.20 | [3MF](3mf/slope-16.3mf) · [STL](stl/slope-16.stl) |
| **slope-24**<br>Thin 24° profile. Compare with upholstery. | 1 | 121 × 56.91 × 3 | 3.20 | [3MF](3mf/slope-24.3mf) · [STL](stl/slope-24.stl) |
| **jaw-test**<br>Full throat and both M4 counterbores. Discard after testing. | 1 | 45 × 32 × 32 | 19.00 | [3MF](3mf/jaw-test.3mf) · [STL](stl/jaw-test.stl) |
| **bolt-test**<br>Try M4 in slot, M5 through plate and ear, M6 across ear. | 1 | 50 × 24 × 21 | 10.87 | [3MF](3mf/bolt-test.3mf) · [STL](stl/bolt-test.stl) |
| **floor-gap**<br>Insert thin end first. Five 20 mm steps from 4 to 12 mm. | 1 | 100 × 18 × 12 | 14.36 | [3MF](3mf/floor-gap.3mf) · [STL](stl/floor-gap.stl) |

## High position · measurement only

| Part | Qty | Size (mm) | cm³ | Files |
|:--|--:|:--|--:|:--|
| **upper-fit-gauge**<br>Handheld fascia and drop gauge only. Remove after measuring. | 1 | 80 × 220 × 3 | 23.26 | [3MF](3mf/upper-fit-gauge.3mf) · [STL](stl/upper-fit-gauge.stl) |

## Digital checks

The two grouped 3MFs passed mesh identity and transformed bed bounds checks. Minimum spacing between part bounding boxes is 9 mm on the sample plate and 11 mm on the holder plate. Use print by layer and verify your slicer placement.

All 15 pairs passed. Both files were read back and matched the same indexed geometry after welding identical STL coordinates. Each copy had one connected shell, opposite edge pairs, a single fan around each vertex, nonzero triangle areas, positive signed volume, CAD dimensions and volume within tolerance, and a flat contact area at Z = 0.

Each part was checked individually at the centre of a 256 × 256 mm bed, with a 250 mm height limit and a conservative 25 × 35 mm front-left exclusion. The [Bambu Studio P1S 0.4 mm profile](https://raw.githubusercontent.com/bambulab/BambuStudio/master/resources/profiles/BBL/machine/Bambu%20Lab%20P1S%200.4%20nozzle.json) specifies an 18 × 28 mm exclusion.

The checks cover mesh topology and placement. They cannot rule out every self-intersection or predict printed tolerances and strength. Slice each part and inspect the preview including brims, supports and any extra copies before printing.
