# Downview Tilt • Landscape camera stand

The tilt adapter reuses the Downview tray, lid and spacers. It raises the long edge nearest the player so the rear camera looks **outward and down**. Matching through-bolts lock the chosen angle on both sides. Start at the middle holes, 45° below horizontal.

**For a clamped, low bench trial only.** The printed stand has no overhead rating. Use the measured angle to set a rated locking head with independent containment and restraints at either ceiling location. Never leave the stand or cassette loose on a suspended panel.

![Camera side at 45°. Orange bolt heads lock the tilt.](images/tilt-45.png)
![Screen side. Both arms bolt onto the original lid.](images/rear.png)

## Choose the angle

The single low hole is the pivot. Count only the five holes along the curved row, from lowest to highest. Use the same hole on both sides. A higher numbered hole points farther into the room. Keep the two front feet flush with the test edge. Ignore the old short-end grooves on the tray when using the stand.

| Hole | Away from straight down | Below horizontal | Horizontal reach at 2 m vertical drop |
|---|---|---|---|
| 1 | 25° | 65° | 0.93 m |
| 2 | 35° | 55° | 1.40 m |
| 3 | 45° | 45° | 2.00 m |
| 4 | 55° | 35° | 2.86 m |
| 5 | 65° | 25° | 4.29 m |

At each position use the vertical distance from the lens to the centre of the intended action and the horizontal distance to the player. The target angle from down is atan(horizontal / vertical). Aim near the middle of the ball's travel, then check shoes, highest kick and both sides of the player in preview. Turn the whole fixture to set left/right aim before locking it. The former Phone 2 location may provide a better cross-view than the desk location. The labels in the table are nominal. Actual play distance and lens position determine the best setting.

![25° from down for play nearby](images/tilt-25.png)
![65° from down for play farther away](images/tilt-65.png)

## Print and hardware per station

| Quantity | Component | Details |
|---|---|---|
| 1 first | [Pin test](3mf/pin-test.3mf) | Pass a real M5 through both bores. Check for droop before the long print. |
| 1 | [Index stand](3mf/index-stand.3mf) | 236 × 134 × 149. Print upright with both feet on the bed. Check the first layer for warp. |
| 1 each | [Left arm](3mf/arm-left.3mf) and [right arm](3mf/arm-right.3mf) | Print on the saved flat faces with sleeves pointing up. |
| 1 set | [Tray](3mf/tray.3mf), [lid](3mf/lid.3mf) and 0–4 [spacers](3mf/tail-spacer.3mf) | Reuse the existing prints if available. |
| 4 sets | M4 × 40 fully threaded socket cap screws | Replace the original M4 × 30s. One Ø9 × 0.8 washer and one nylon insert nut per screw. |
| 4 sets | M5 × 55 fully threaded socket cap screws | Two pivots and two angle locks. Two Ø12 × 1.2 washers and one nylon insert nut per screw. |
| 2 | Suitable bench clamps | Grip the flat rear crossbar to a stable bench. No contact with moving parts. |

Use 3 and 4 mm hex keys, 7 and 8 mm spanners, spare locking nuts and firm non-marking lining material. Check actual fastener sizes against [the CAD assumptions](CHECKS.md). Use a new locknut if its locking resistance diminishes. Orange on the renders identifies the two ordinary M5 locking bolts.

For the P1S start with PETG, 0.4 nozzle, 0.20 layers, 5 walls, 5 top and bottom layers and 25–30% gyroid. Use the same profile for the samples. Print by layer, one file at a time, in mm at 100%. Start without support. Preview horizontal holes, screw pockets and the long U frame carefully. A 4 mm outer brim may help adhesion. Check exclusions, keep the frame centred and reject curling or splayed cheeks. The [full list](PARTS.md) includes STLs and geometry-only 3MFs. The optional wall and cap samples duplicate the bare cassette stack, so add an arm or a 10 mm spacer when checking the longer M4 screw.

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
![Single pivot below the arc. Middle locking hole shown in orange.](images/side.png)

1. Set the base on a stable low bench over a soft catch surface. The open U faces the player. Clamp the rear crossbar securely at both ends, clear of the holder's sweep. No free-standing edge use.
2. Fit a dummy of matching dimensions and weight first. With the phone screen up and camera through the opening, rotate the whole cassette on the bench so the active lens is nearest the player-facing long edge. The camera opening may be at either end. The front long edge rises as you tilt.
3. Stand on the player side looking at the mount. Fit one arm across each short end on top of the lid. Both pairs of sleeves face outward. The sleeve closest to the middle of the arm is the pivot. The other sleeve must be toward the player. If reversed, swap the arms between ends. Fit the M4 × 40 screws upwards from the underside recesses through the lid and arms, with washers and locknuts on top. Tighten diagonally until seated without crushing the plastic.
4. Support the assembled cassette between the uprights. Allow 215 mm across the sleeve ends inside the 216 mm opening. The 0.5 mm nominal gap per side is small. If the parts bind, check warp and hole quality. Never force the frame apart.
5. Align both pivot sleeves to the single low holes. From the outside insert each M5 × 55 with one washer under the head. Pass through the upright and sleeve, then add a washer and locknut inside. Keep supporting the cassette until all four M5 bolts are installed.
6. Raise the player-facing edge until the other sleeves align with the same numbered holes. Fit both locking bolts with the same stack. Check each bolt actually traverses its sleeve and fully engages its locking insert. Threads should project beyond each nut. Snug the joints without bending the uprights. Check the cassette cannot rock, release or change angle.
7. To adjust, support the cassette throughout. Ease the pivots if needed, remove both angle bolts, rotate and refit both bolts at matching holes. The pivots alone cannot hold the setting. Do not adjust above people. Remove the cassette from the stand before opening it.
8. Test the dummy through all settings and for the intended session duration before using the phone. Inspect for slipping, creep, cracked layers or panel contact. Recheck after any bump. Then test the actual image, accidental touches, lens clearance and heat. Keep cables out of the rotation path and walkways.

## Overhead use

The stand is a bench aiming prototype. Neither the printed tilt mechanism nor the cassette is a structural overhead support. Use a professionally specified metal enclosure and a positively locking tilt head independently anchored to verified structure, with no load on the panels, suspension wires or luminaires. Transfer the measured angle to that head. The enclosure must retain the complete cassette and loose parts even if the print breaks. Provide a retained clear window below the cameras, a separate rated assembly safety bond and an independent phone-capture harness or pouch with its own restraint to a separate verified structural point. The restraints must bypass the prints. Confirm all fit and optical clearances with the actual enclosure.

Have facilities verify the structure, services, ratings, connections, impact exposure, fall paths, traffic clearances and safe access. See [DGUV Information 215-313, sections 1 and 2.3](https://publikationen.dguv.de/widgets/pdf/download/article/597). Without a verified installation, keep this setup at bench level only.

## Verification and source

The [checks](CHECKS.md) are digital and assume a level mock edge. Neither slicing, printing, stability nor the actual overhead hardware has been validated. Extract the archive before opening the guide. With Node 24, run `npm ci` once, then `npm test` for exports and checks or `npm run build` for all files. The tilt geometry and angles are in `tilt.mjs`, cassette dimensions in `model.mjs`, and assembly tests in `checks.mjs`. Recheck settings, hardware and documentation after edits.

