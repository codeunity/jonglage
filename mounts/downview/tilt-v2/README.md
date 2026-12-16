# Downview V2 • Level, down and up

**0° means looking horizontally across the room.** The new stand has 11 locking positions from straight down to 45° up. The original arms, tray, lid, spacer bars and tilt hardware still fit. If you have already printed the previous tilt kit, you only need [plate 02](plates/02-stand.3mf).

**Clamped bench prototype only.** Keep it off suspended ceiling panels. Use the measured angle to set a rated, independently supported enclosure with secondary restraints at height. See the installation section below.

![Level at hole 8, directly under the V notch](images/tilt-90.png)
![45° up at hole 11](images/tilt-135.png)

## Print on a Bambu Lab P1S

Download and extract the ZIP first. The four numbered plates below contain all the prints for one bare Galaxy S20 FE 5G. The [individual STL and 3MF files](PARTS.md) are alternatives for replacements or different spacer quantities. The plate files contain geometry only. Do not send these files directly to the printer as toolpaths.

| Order | File | Contents |
|---|---|---|
| 01 | [Test and FE pads](plates/01-test.3mf) | 12 pieces. One M5 test, three M4 test pieces and eight optional rigid pad backings. |
| 02 | [Stand V2](plates/02-stand.3mf) | One upright U frame, 236 × 146 × 154. The feet sit flat on the bed. |
| 03 | [Phone tray](plates/03-tray.3mf) | One tray. Keep the four screw recesses on the bed. |
| 04 | [Lid, arms and two spacers](plates/04-lid-arms-spacers.3mf) | Five pieces. The two arms have their sleeves pointing up. Two bars suit a bare FE. |

1. Open a new project in Bambu Studio. Choose Bambu Lab P1S, 0.4 mm nozzle, your actual build plate and your filament profile. Start with PETG and a clean, compatible plate. Use the same filament for the trial and the frame.
2. Drag **one** numbered 3MF onto the empty plate. Choose geometry only if asked. Keep it at 100% in mm. Keep the provided orientations, print by layer and verify the piece count. If Studio combines meshes, make sure all the separate shapes are still present in Preview.
3. Start with the 0.20 mm Standard preset, 5 wall loops, 5 top and bottom shell layers and 25–30% gyroid infill. Start with supports off. Click **Slice plate**. Inspect the first layer, the horizontal holes, the M4 head recesses and any printer exclusion warnings. On 02, try a 4 mm outer brim if needed. Keep the frame centred. Skip the brim on the grouped plates unless you confirm clearance.
4. Click **Print plate**, verify the printer and spool mapping, and send 01. Let it cool. Check an M5 bolt passes freely through both bores of the tall sample. Stack the trial wall, trial cap and the small 10 mm thick dummy arm with their holes aligned. Insert an M4 × 40 screw from the large recess and fit a washer and locknut. The head should sit inside the recess and about two threads or more should extend beyond the nut. Remove only light burrs. Reprint a poor fit before starting the large frame.
5. Print 02, 03 and 04 as separate jobs. Reject a warped base, splayed uprights, cracks or blocked holes. For a second station repeat 02–04, adjusting spacer count as needed. See [Bambu Lab’s P1S quick start guide](https://cdn1.bambulab.com/documentation/quick-start-59b0cefdc0fc4/P1S/English%20version-Quick%20Start%20Guide%20for%20P1S.pdf#page=11).

## Galaxy S20 FE 5G

[Samsung’s dimensions](https://www.samsung.com/us/business/support/owners/product/galaxy-s20-fe-5g-us-cellular/) are **159.8 × 74.5 × 8.4 mm** without a case. Use **two 10 mm tail bars**. The calculated remaining pad thicknesses are 2.2 at the tail, 9.75 per side and 8.6 below the lid. These are starting dimensions for the phone body. Verify the camera bump and both side buttons with the device in hand.

Plate 01 includes four wider 14 × 8 × 7.6 backing pieces for the side pads and four smaller 12 × 6 × 6.4 pieces for the lid. These replace part of the pad thickness. Bond the flat bases to the plastic, keep the full soft facing toward the phone and include the adhesive in the thickness. Allow about **2.15 mm** of soft facing plus adhesive on each side and **2.2 mm** under the lid. The tail pad is separate. Use the pad positions in the table below. Move the side pads clear of the buttons and avoid pressure on the glass. If the rim cannot take the contact, use a protective case and resize.

**With a case or another phone**, enter your actual measurements in the calculator. Omit the FE backings if they leave too little room for a soft liner. Make the total pad thicknesses shown by the calculator. The camera, controls and screen must stay clear.

## Select the tilt

The centre hole in each upright is the pivot. Count only the outer holes along the arc, from the front of the open U over the top toward the rear crossbar. Hole 8 is directly below the V notch. Use matching holes left and right. The orange heads in the pictures mark the two M5 angle-lock bolts.

| Hole | Camera elevation | Use |
|---|---|---|
| 1 | −90° straight down | Requires an opening below the lens. The board blocks the view and a wide shot can include the frame. |
| 2–7 | −65°, −55°, −45°, −35°, −25°, −15° | Look down. Start at hole 4 for a diagonal view. |
| 8 | 0° level | Lens and target at the same height. |
| 9–11 | +15°, +30°, +45° | Look up from a low position. Start at hole 9. |

![Hole 4, looking 45° down](images/tilt-45.png)
![Hole 9, looking 15° up](images/tilt-105.png)

Set the left/right direction by turning the base before clamping. The front edges of the feet should be flush with a stable bench edge for downward views. Ignore the original tray grooves. Check both shoes and the highest kick with a live preview. The sample field cleared the stand and test board at holes 2–11. The actual field depends on the lens and placement.

## Hardware per station

| Quantity | Component | Details |
|---|---|---|
| 4 sets | M4 × 40 fully threaded socket cap screws | Replace the flat tray’s M4 × 30s. One Ø9 × 0.8 washer and one nylon insert nut per screw. |
| 4 sets | M5 × 55 fully threaded socket cap screws | Two pivots and two angle locks. Two Ø12 × 1.2 washers and one nylon insert nut per screw. |
| 2 | Bench clamps | Grip the flat rear crossbar, clear of the rotating assembly. |

Use 3 and 4 mm hex keys, 7 and 8 mm spanners, spare locking nuts and firm, non-marking lining material. Check actual fastener sizes against [the CAD assumptions](CHECKS.md). Replace a locking nut if its resistance diminishes.

## Fit the phone

Measure the cased phone in mm. L is length, W width and T body thickness including the screen rim, excluding the camera bump. Nominal range **136–180 × 64–90 × 7–15**. The bump must fit the 60 × 94 opening and project no more than 6 below the case back. Check buttons, camera and case shape on the real device. Keep adhesive on printed parts. Use firm backing with a soft face for wider gaps.

Measure along the tray from the phone's short camera end, 10 from the outer end of the print. Centre the handset across the tray. All pad dimensions include adhesive.

| Location | Pad size and position |
|---|---|
| Camera-side back | Two 16 × (W − 14) × 2 pads on the solid floor at 70 and 119 from the camera end. |
| Camera end | One 30 wide × T high × 2 pad across the centre of the short wall. |
| Long edges | Two 14 long × T high pads on each side. Thickness (94 − W)/2. Start 24 from the camera end and 21 from the opposite end to the pad centres. Move clear of buttons. |
| Closed end | Put N = floor((180 − L)/10) spacer bars across the width against the closed end. Add a central 30 wide × T high pad of thickness 182 − L − 10N between bars and phone. For zero bars, put it on the wall. |
| Under the lid | Four 12 × 6 pads of thickness 17 − T. Place one near each case rim under each bridge centred 35 and 99 from the camera end. Keep pressure off the display. |

For a 158 × 76 × 12 case use two bars and pads 4 thick at the tail, 9 on each side and 5 under the lid. Confirm the lid sits flat without forcing it. Reject any fit that flexes the device or permits shifting.

## Assemble at bench height

![Longer M4 fasteners pass through each arm above the lid.](images/conversion.png)
![The silver pivot is below the orange 0° lock at hole 8.](images/side.png)

1. Set the base on a stable low bench over a soft catch surface. The open U faces the player. Clamp the rear crossbar securely at both ends, clear of the holder's sweep. No free-standing edge use.
2. Fit a dummy of matching dimensions and weight first. With the phone screen up and camera through the opening, rotate the whole cassette on the bench so the active lens is nearest the player-facing long edge. The camera opening may be at either end. As the phone rotates from flat to level, the front long edge rises.
3. Stand on the player side looking at the mount. Fit one arm across each short end on top of the lid. Both pairs of sleeves face outward. The sleeve closest to the middle of the arm is the pivot. The other sleeve must be toward the player. If reversed, swap the arms between ends. Fit the M4 × 40 screws upwards from the underside recesses through the lid and arms, with washers and locknuts on top. Tighten diagonally until seated without crushing the plastic.
4. Support the assembled cassette between the uprights. Allow 215 mm across the sleeve ends inside the 216 mm opening. The 0.5 mm nominal gap per side is small. If the parts bind, check warp and hole quality. Never force the frame apart.
5. Align both pivot sleeves to the two centre pivot holes. From the outside insert each M5 × 55 with one washer under the head. Pass through the upright and sleeve, then add a washer and locknut inside. Keep supporting the cassette until all four M5 bolts are installed.
6. Rotate the cassette until the other sleeves align with the same numbered holes. Fit both locking bolts with the same stack. Check each bolt actually traverses its sleeve and fully engages its locking insert. Threads should project beyond each nut. Snug the joints without bending the uprights. Check the cassette cannot rock, release or change angle.
7. To adjust, support the cassette throughout. Ease the pivots if needed, remove both angle bolts, rotate and refit both bolts at matching holes. The pivots alone cannot hold the setting. Do not adjust above people. Remove the cassette from the stand before opening it.
8. Test the dummy through all settings and for the intended session duration before using the phone. Inspect for slipping, creep, cracked layers or panel contact. Recheck after any bump. Then test the actual image, accidental touches, lens clearance and heat. Keep cables out of the rotation path and walkways.

## Overhead use

The stand is a bench aiming prototype. Neither the printed tilt mechanism nor the cassette is a structural overhead support. Use a professionally specified metal enclosure and a positively locking tilt head independently anchored to verified structure, with no load on the panels, suspension wires or luminaires. Transfer the measured angle to that head. The enclosure must retain the complete cassette and loose parts even if the print breaks. Provide a retained clear window below the cameras, a separate rated assembly safety bond and an independent phone-capture harness or pouch with its own restraint to a separate verified structural point. The restraints must bypass the prints. Confirm all fit and optical clearances with the actual enclosure.

Have facilities verify the structure, services, ratings, connections, impact exposure, fall paths, traffic clearances and safe access. See [DGUV Information 215-313, sections 1 and 2.3](https://publikationen.dguv.de/widgets/pdf/download/article/597). Without a verified installation, keep this setup at bench level only.

## Verification and source

The [checks](CHECKS.md) are digital and assume a level mock edge. Neither slicing, printing, stability nor the actual overhead hardware has been validated. Extract the archive before opening the guide. With Node 24, run `npm ci` once, then `npm test` for exports and checks or `npm run build` for all files. The tilt geometry and angles are in `tilt.mjs`, cassette dimensions in `model.mjs`, and assembly tests in `checks.mjs`. Recheck settings, hardware and documentation after edits.

