# Jonglage room setup

## Prepare one reusable board

1. Print both pages of [Jonglage-A4.pdf](Jonglage-A4.pdf) on DIN A4 at **actual size, 100%**. Turn off fit-to-page. Use matte white paper.
2. Measure both 100 mm test lines with a ruler. The large black square should measure 170 mm across its outside edges. Measure it vertically too. If the width and height differ by more than 1 mm, fix printer scaling before using it. Enter the measured width in the wizard.
3. Mount one sheet on each face of a rigid, flat backing. Keep the margins white and uncovered. Both patterns work independently, so the two faces need no special alignment.
4. Optionally print **two** [feet with a 6 mm slot](Board-foot-6mm.stl) for a board around 5 mm thick. Print at 100%, base down, without supports. Each foot is 26 × 120 × 24 mm. Use them on a level tabletop for upright captures. Remove them for the flat floor reference and check. These parts have been checked digitally and still need a physical fit test.

## Capture in the desktop app

Pause play, finish any active recording and choose the two to four cameras to include. Avoid changing zoom, lens, resolution, orientation or crop after setup. Hold each pose until the wizard has checked it. If the board is small in one view, turn it to face a neighbouring pair and move closer.

**Lens side** — For a new lens, take ten close shots with the checkerboard. Fill most of the picture, try different distances and tilt towards each edge. In landscape, it helps to hold the sheet sideways. Include shots near all four corners of the image. The app can reuse matching lens measurements. Repeat them when you change zoom or the same camera starts using a different crop.

**Room side** — Fix the cameras in position. For every placement, two or more cameras must see all four corners of the large square. They can be different pairs at each position.

- Set the floor origin with the square face up, flat in the centre of play. Point the arrow towards the clock wall.
- Take seven more placements across the play area and at different heights as prompted. Make sure each camera sees at least three of the first eight placements. Each camera should share at least two placements with a neighbour, linking the cameras together.
- For the independent floor check, lay the board flat again at least half a metre from the first location. For the other check, hold it at chest height in a new spot. Each camera must appear in at least one of these two checks.
- Choose **Check and save**. The app keeps the previous calibration if verification fails. Move a camera after setup and the room placements need repeating. The lens measurements can still be reused with the same lens and capture mode.

The square's centre on the first floor capture defines the origin. World coordinates are in metres, with +X right, +Y up, and the arrow pointing towards −Z. Each saved pose converts a world point to OpenCV camera coordinates using `rotation * world + translation`. The lens parameters use the still's pixel dimensions and distortion order `k1, k2, p1, p2, k3`.

## Installation and diagnostics

The desktop app runs the solver locally during setup. From the repository root on Windows x64, run the following once if the calibration environment is missing.

```powershell
& .\calibration\install.ps1
```

The installer downloads a hash-checked Python runtime from NuGet and installs pinned binary packages in a dedicated per-user environment. It leaves the global PATH and Python installations unchanged. For a custom environment set `JONGLAGE_PYTHON` to the full executable path before launching the desktop app. The tested interpreter is CPython 3.13.

For development, a capture directory uses `lens/<camera-key>/<index>.jpg` for lens views and `room/<placement>/<camera-key>.jpg` for shared poses. Lens and room shots must share the same dimensions per camera. Place names are `floor`, seven distinct training names, `check-floor` and `check-high`. Additional names starting with `check` are reserved for verification. A camera with no lens directory needs a matching profile from `--prior`. The solver never uses saved camera positions from a prior file.

```powershell
$python = "$env:LOCALAPPDATA\Jonglage\calibration-env\Scripts\python.exe"
& $python .\calibration\test_calibration.py -v
& $python .\calibration\solve.py .\calibration\captures .\calibration\captures\room-v1.json --marker-mm 170
```

The solver fits the close views, initializes camera pairs with shared views, then jointly minimizes corner reprojection error over camera and board poses while holding the origin fixed. The two check placements are excluded from fitting. Their corners are triangulated independently to check room geometry, marker size, floor level and image errors. These checks reduce risk of a bad solve. They cannot detect a common scale error from entering the wrong marker width. Synthetic test accuracy is not a measurement of gameplay accuracy.

The PDF and STL are ready to use. To regenerate them, install `reportlab==4.5.1` in a development environment with the solver dependencies and run `generate.py`. The optional PDF rasterization test uses Ghostscript. The rest of the tests need only the solver dependencies.
