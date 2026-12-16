# Downview • Camera-down phone cassette

Use the same design at both positions. The phone lies screen up. Its rear lenses look straight down through a 60 × 94 opening. The bolted lid, walls and floor capture the handset even if you pick up the cassette. The closed end stays inboard. The whole cassette can still slide, tip or fall if it is loose.

**Use the print for a bench trial. Never leave it loose on either overhead panel.** The photographs show suspended panels and lights. A ball resting on a panel does not verify its sustained edge capacity, resistance to impacts or attachment points. The cassette is an insert. See the installation section before considering any use at height.

![The assembled cassette on a low bench. The grooves mark the test edge.](images/above.png)
![The rear camera viewed from below](images/bottom.png)

## Which view to try

At the former Phone 2 position, try a high view across the laptop's line of sight first. At the desk position the angle may duplicate the laptop if it points toward the same side of the player. A straight-down view centres on the floor directly beneath the lens. Rotating a flat phone changes the picture orientation but cannot bring a distant play area to the centre.

Measure vertical distance H from the lens to the target height and horizontal distance D to the play area. A head aimed at that target needs atan(D/H) away from straight down. For example D = 1.5 m and H = 2.0 m needs about 37°. If the ball is off to one side, have the installer aim the entire independent enclosure on a rated locking head. Do not prop a loose tray on a wedge. Check both players' feet and the ball apex in live preview. One image may lose the ball above a player's head. Keep the laptop's lower view.

## Print list for one phone

Use Bambu Studio with the P1S selected. The [individual file list](PARTS.md) includes STLs and geometry-only 3MFs. Use one format per part at 100% in mm. Repeat for the second station if using both.

| Quantity | File | Purpose |
|---|---|---|
| 1 + 1 first | [Trial wall](3mf/trial-wall.3mf) and [trial cap](3mf/trial-cap.3mf) | Test one real bolt, underside recess and lid stack |
| 1 | [Tray](3mf/tray.3mf) | Place the flat underside with four large recesses on the bed |
| 1 | [Lid](3mf/lid.3mf) | Print flat on its own plate |
| 0–4 | [Tail spacer](3mf/tail-spacer.3mf) | Each bar fills 10 mm of the length. See sizing below |

Start with PETG, 0.4 nozzle, 0.20 layers, 5 walls, 5 top and bottom layers and 25–30% gyroid. Use the same settings for the small samples. Try without supports. Check the sliced recess roofs, clean off droop and verify the bolts seat fully. Add an outer brim if the long edges curl. Reject a warped base, separated layers or damaged screw seats. Keep print orientation as supplied. No G-code or load rating is included.

Buy four fully threaded M4 × 30 socket cap screws with Ø7 × 4 heads, four Ø9 × 0.8 M4 washers and four M4 nylon insert nuts up to 5 high. Use a 3 mm hex key and 7 mm spanner. Also get clean, non-marking, firm closed-cell foam in 2 mm sheets and thicker packing strips. Keep all adhesive on the plastic. Where a large gap needs filling, use firm backing with a thin soft facing. Dimensions below include the adhesive and facing.

## Size the pads

Measure the cased phone flat in mm. L is the long dimension, W the short dimension and T the body thickness including the raised case rim, excluding the camera bump. The initial limits are **L 136–180, W 64–90, T 7–15**. The bump must fit the opening and project no more than 6 below the case back, including lens protectors. Check with an empty case or dummy. Real buttons, camera geometry, thick rounded corners and curved glass can rule out a phone within these limits.

The datum for all distances along the tray is the phone's short camera end, **10 mm from the outside nose**. Centre the handset across the tray. The phone back sits 7 above the underside. Keep the camera, all switches and microphones clear. Shift the side pads if necessary or reject an unsuitable case.

| Contact | Cut and place |
|---|---|
| Under the back | Two 16 × (W − 14) × 2 pads on the solid floor. Centre them at 70 and 119 from the camera end. |
| At the nose | One 30 wide × T high × 2 pad across the centre of the short wall. |
| Along both sides | Two 14 long × T high pads per side. Each is (94 − W)/2 thick. Start 24 from the camera end and 21 from the opposite end, measured to pad centres. |
| At the tail | Put N = floor((180 − L)/10) spacer bars across the full width against the closed end. Add a central 30 wide × T high pad of thickness 182 − L − 10N between bars and phone. For zero bars, stick the pad to the end wall. |
| Under the lid | Four 12 × 6 pads of thickness 17 − T. Place one near each case rim under each bridge, centred 35 and 99 from the camera end. Bear on the protective rim and avoid pressing the display. |

For a 158 × 76 × 12 case use two bars, 4 mm of tail pad, 9 mm at each side and 5 mm below the two lid bridges. Round bar count down, then verify the remaining space with the actual prints. Use less packing if the lid cannot close flat without force. Do not clamp a battery or squeeze the phone between rigid surfaces.

![Exploded view with four screws from below, spacers in orange and screen facing up](images/open.png)
![The empty tray with the example pads and two tail spacers](images/inside.png)

## Assemble and test at bench height

1. Try the two small printed pieces together. Pass the screw up through the large recess, seat the head, add the cap, then washer and locking nut. The head should sit 3 mm inside the base and the thread should extend about 2 mm past the nut. Check full engagement with the locking insert.
2. Work over a padded surface. Fit the tray liners and tail bars. Place a same-size, same-mass dummy camera side down, with the simulated bump entirely inside the opening. The rear lens must never touch a support surface. Check all four edges are cushioned. No sliding, rattling or rocking should be possible once closed.
3. Align both lid grooves with the tray grooves. The solid lid end covers the tail bars. Fit all four screws from underneath. Add washers and locking nuts above the lid. Tighten diagonally until the lid sits flat against the rim. Avoid crushing the print. Replace nuts if locking resistance diminishes.
4. Over the cushion, turn the closed dummy cassette through all orientations. Reject any shift, lift, visible bow, loosening or ability to work an edge free. Set it on a low mock edge with the two grooves aligned to the edge. The camera end projects 65 mm and 143 mm remains inboard. Secure the test piece against sliding. Test for rocking, cable pull and disturbance using the dummy. Never try a drop test overhead.
5. For a live bench trial, fit the phone and verify the camera is clear with the enclosure geometry mocked up. Check accidental touches, the entire field including wide-angle modes, focus and temperature for a full session. The screen bridges obstruct parts of the display. Start capture before closing if needed. Avoid trailing leads. Unload before changing anything.
6. The panel may crop the inboard part of the image. For example, with a lens 21 from the phone end, 3 above the underside and a 40 thick panel, the visible angle toward the panel is about atan((55 − 21)/(40 + 3)) = 38° from vertical. An actual window and support also change the view. If the panel intrudes, move the independently supported enclosure clear of the edge. Do not increase a loose overhang.

## Installation at the two panels

The bench model measures **208 × 120 × 29**, or **37 high including the M4 threads**. Allow extra room for all connections, removal and padding. No panel thickness was assumed in the CAD. The grooves are visual marks only.

Have facilities identify each panel and its permissible loads and verify hidden services and actual structural attachment points. Keep the camera away from heads, likely strikes, lights, sprinklers and access routes. Ceiling-island load limits depend on the exact product and support arrangement, as illustrated by [Ecophon's load guidance](https://prod.ecophon.com/ch/product-selector/functional-demands/mechanical-properties/). The photos cannot identify this product.

For each position specify an independently supported, positively locking metal enclosure rated for the installed orientation and total load. It must physically enclose the whole insert and all loose pieces even if the print breaks. Use a retained clear optical window under the camera and a closed metal support below the rest. The window needs a clear sightline across the full lens bay. An internal clear space of 215 × 130 × 45 is only a starting envelope before adding safety gear. Check the actual hardware drawings. Keep the assembly off the suspended panel, its wires and any lights. Use a locked head at the required angle and remove the assembly when finished.

Require a separate rated assembly safety bond to verified structure, and a separate rated phone-capture harness or pouch with its own restraint to another verified structural point. The phone restraint must bypass the print and primary enclosure. Verify a protected route for the restraint through the lid and enclosure, including clearance for the lock and optics. Recheck all fit dimensions with the harness. If the combination interferes, do not install it. The printed openings and bolts are not tether points. Have a qualified installer review the hardware, fall paths, restraints, accidental loads and local requirements. See [DGUV Information 215-313, sections 1 and 2.3](https://publikationen.dguv.de/widgets/pdf/download/article/597) for overhead safety principles. No suitable verified hardware or structure means no overhead use.

## Source and verification

[CAD check results](CHECKS.md) cover digital fit, hardware, lens clearance and balance assumptions. The prototype has not been physically printed, load-tested or approved for overhead use. No specific overhead hardware has been selected.

With Node 24, run `npm ci` in the extracted folder, then `npm test` to regenerate the meshes and checks or `npm run build` for the whole kit. Edit `model.mjs` for geometry, `checks.mjs` for verification and `views.mjs` for illustration positions. The lid and tray share one coordinate system. Recheck dependent dimensions, instructions and hardware if you change the design.

