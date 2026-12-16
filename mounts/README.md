# Jonglage • Camera mounts

**Prototype 01 · Bambu Lab P1S · all dimensions in mm.** No physical prints or load tests yet. The adjustable holder moves between two bases. Build two holders if both phones will be on the low mounts at once. The overhead system is separate.

![Padded saddle over the couch edge](images/saddle.png) ![Floor sled with long tongue behind the phone](images/sled.png)

**I would start with the couch top**, aimed across the player from the opposite side to the laptop. I expect fewer foot-level obstructions there. The floor view is worth trying as a second angle if the phone can sit outside the kick zone. A high diagonal view is the better long-term complement if facilities can approve it.

**Quick start** · [Six fit samples on one plate](plates/first-checks.3mf) · [Complete three-piece holder plate](plates/shared-holder.3mf). Open as geometry, print by layer and verify the object count. The bases print separately. Skip the corresponding individual files if using these plates.

Use the [print list and individual downloads](PARTS.md), [upper installation brief](UPPER.md) and [digital checks](CHECKS.md). The offline **Guide.html** includes all three plus a fit calculator. Extract the whole ZIP before opening the guide.

## 01 · Test before committing

![Quick prints including the jaw, fastener block, floor steps and a slope strip](images/trials.png)

1. Measure the device **in its playing case**. In landscape, L is end to end, H is bottom to top, T is thickness where the two lower hooks touch. The design range is **L 136–180, H 64–90, T 7–15**. A camera bump can stand proud only outside the hook and strap areas. Use a straight, rigid, non-slippery case with a raised screen rim. Foldables, curved edges, grips and bulging cases need individual evaluation.
2. Print `bolt-test` and `jaw-test` first. M4 should slide in the slot and fit the jaw holes. M5 must pass both its vertical and sideways holes, M6 the larger sideways hole. The M4 heads must sit fully recessed. Test with your intended liners on a case or dummy. Check the rear lip still overlaps the case, both shelves support the bottom, and no contact lands on a button, glass edge, microphone or camera bump.
3. For the saddle, compare the three slender `slope` prints against the upholstery before choosing a pair. On the combined plate, mark the 8°, 16° and 24° strips from front to back before lifting them. The 8° strip has the least flare. For the floor, use `floor-gap`. For the high position, print only `upper-fit-gauge` and see the separate brief.
4. Reject cracks, delamination, visible sag, warped feet or sharp edges. Remove strings and soften contact edges. If a horizontal hole has a small droop, clean it by hand to a running fit with the actual fastener. Reprint a poor hole. Do not scale the whole model to fix a bore.

## 02 · Print and buy

Start with PETG on the P1S, 0.4 nozzle, 0.20 layers, 5 walls, 5 top and bottom layers and 30–35% gyroid. Use the filament maker's profile and compatible build plate. These are starting settings for a supervised trial. Use the same material for the fastener samples. PLA is fine for measuring strips and the handheld gauge.

Open **one format** for each item in Bambu Studio at 100% in mm. Confirm the selected machine and material. Keep the saved orientations, with the jaw shelves down, slotted rail face flat, bases upright and cheeks on their broad side profiles. Start without supports and inspect the sliced hole ceilings and strap slots. Use local support only if the coupons show it is needed. A 5 mm outer brim can help the tall cheeks or curling base corners. Check brims and duplicate parts against exclusions. Keep any brim on the grouped plates to 3 mm or less or rearrange the parts. No G-code or vendor presets are bundled.

| Build | Print | Other parts |
|:--|:--|:--|
| Each low holder | 1 each of `jaw-left`, `jaw-right`, `tilt-rail` | 4 × M4×20 socket cap screws, 4 × Ø9 × 0.8 washers, 4 × M4 nylon insert nuts. Two 10 × 350 soft nonstretch hook-and-loop straps and liners below. |
| Each occupied tilt joint | Post is integral to each base | 1 × M6×40 socket cap screw, 2 × Ø18 × 1.6 washers, 1 × M6 nylon insert nut, 1 × firm Ø20 × 2 fibre friction washer with Ø6.6 bore between the ears. |
| Couch | 1 × `saddle-bridge`, 2 × the **same chosen** cheek | 4 × M5×25 socket cap screws, 8 × Ø15 × 1.2 washers, 4 × M5 nylon insert nuts, two 5 thick foam pads, 25 wide adjustable webbing with secure end loops and a lockable buckle sized to the furniture. |
| Floor | 1 × `floor-sled` | Thin non-marking high-grip sheet under the plate. Check its thickness in the sofa gap. |
| Upper | 1 × handheld gauge | Separate rated metal equipment and two independent restraints specified in the [upper brief](UPPER.md). |

Use fully threaded bolts. Washer dimensions are outside diameter × thickness, with through bores to suit the bolts. The model assumes M4/M5/M6 head diameters ≤7/8.5/10, heights ≤4/5/6 and nut heights ≤5/5/6 respectively. Nominal thread beyond the nut is 3.4, 1.6 and 4.8 mm. Check the actual stack, fully engage the locking insert and leave threads visible. Keep spare locking nuts and replace any that lose prevailing torque. Use 3/4/5 mm hex keys and 7/8/10 mm spanners for the specified hardware, checking the actual sizes. Tighten only enough to prevent movement without crushing the plastic.

## 03 · Assemble the landscape holder

![Jaw and rail arrangement, viewed from the camera side](images/jaws.png)

**Cut the liners for each jaw.** Use clean, firm, non-marking closed-cell foam or silicone. Keep adhesive on the print only. Dimensions are the installed values, including adhesive. For thick rear packing use a firm shim under a thin soft facing. Avoid thick, springy layers that let the phone rock.

| Face | Piece for each end | Placement |
|:--|:--|:--|
| Screen | 57 × 24 × 2 | Against the long inside wall, over the recessed heads. Fit after setting length. Prefer contact on the protective case rim. |
| Short end | T × 24 × 2 | Centre across the phone thickness. |
| Bottom shelf | 19 × 17 × 2 | Fully supported on the ledge, below the case. |
| Rear lip | 6 × 24 × **(17 − T)** | On the inside of the short hook. Example T = 12 takes 5 mm total packing. |

1. Face the phone's rear cameras toward you. Place the left and right hooks with the shelves below and the lips facing you. The long flat jaw arms sit on the rail's flat face. The pivot ear points away from you, on the **left** of centre. Insert both M4 screws per jaw through their deep pockets, then through the rail slots. Put a washer and locknut on each screw behind the rail. The drawing separates the pieces for clarity. Apply screen pads **after** tightening.
2. Set the hard inside end-to-end span to **L + 4**, symmetrically about the rail centre. Use a ruler or rectangular dummy. Lock both screws on each side so a jaw cannot rotate or slide. Fit all liners. Seat the lower pads just above the shelf so they cannot curl underneath the case. The 19 throat spans 2 of screen pad, T of device and 17 − T of rear packing. Recheck after compression. Never let a screw head, printed edge or hard shim bear on the device.
3. Slide the dummy down through the open top until seated on **both** ledges. The lower 25 mm near each end is a contact zone. Orient the rear lenses high and clear. The short lips overlap about 7 mm at the ends. Check that the actual rounded case does not slip past them. If buttons or ports interfere, check whether you can reposition the bands while keeping the camera at the top. Reject an incompatible case.
4. Close **both straps** vertically around the phone, jaws and rail. Run each just outside the centre ribs and inside its M4 nuts. Start the centres at ±max(23, L/2 − 53) from the phone midpoint. For L = 158 that is 26 each side. Keep the soft face toward the device. Put the fastening overlap on the back of the rail clear of the joint, use the strap maker's full overlap and secure tails. Move a band only within the clear channel, outside controls and camera sightlines. Do not squeeze buttons or flex the display. Without both straps the open top allows release.
5. The rail covers part of the screen and straps can register touches. After the dummy passes the tests in section 06, repeat with the phone. Start the camera before insertion if necessary. Check preview, focus, framing and heat with the straps fitted. Avoid trailing leads. Support the phone as you undo both straps and lift it straight out.

![Camera side showing both retaining straps](images/head.png) ![Screen side with sliding nuts and centre pivot](images/back.png)

**Tilt and interchange.** At zero tilt align the two horizontal bores. From the camera side, stack from left to right as M6 head, washer, rail ear, 2 mm friction disc, base ear, washer, locking nut. Support the assembly while adjusting. Limit travel to **20° down through 30° up**. There are no hard stops. Tighten to hold and mark the angle. If the joint drifts, unload it. To change bases, take the phone out, remove the M6 fastener, transfer the complete rail and refit the disc and hardware. Leave the jaw spacing set.

## 04 · Fit the couch saddle

![Adjustable feet, relief over the seam and tilt post](images/cheeks.png)

The photograph shows raised piping and a changing taper. The reported 15–20 at the crown and 70–100 lower down do not fix a slope without a depth. The bridge should float **at least 10 above the highest piping** in the loaded test. Start with a straightedge at that planned underside level. Measure full soft width without squeezing at 22, 62 and 102 below that plane. For exactly 10 clearance these are 12, 52 and 92 below the seam. Check the full 104 mm span along the couch and at least 121 of free depth below the bridge. Avoid a curved end or the corner where two seams meet.

| Cheek angle from vertical | Opening at 22 | At 62 | At 102 |
|:--|:--|:--|:--|
| 8° | 11.8–59.8 | 23.1–71.1 | 34.3–82.3 |
| 16° | 15.6–63.6 | 38.6–86.6 | 61.5–109.5 |
| 24° | 19.5–67.5 | 55.1–103.1 | 90.8–138.8 |

Openings include 5 mm pads per side. All three columns move together. For a given row add the **same amount** from 0 to 48 to all three low values, and add it to 18 to obtain the hard flange gap G. For example, 16° with G = 24 gives about 21.6, 44.6 and 67.5. Start with the 16° profile for comparison. If no pair matches both sides broadly, use the floor option or edit the cheek angle. Never force a mismatch by compressing the seam.

1. Cut each liner 94 wide and 5 thick. Cut the length along the face to about 81, 83 or 88 for 8°, 16° or 24°. Centre it side to side and span the zone 22–102 vertically below the flange top. Keep the lower slot clear. Check fabric compatibility on a hidden area.
2. Put the two horizontal flanges **under** the bridge, pointing outward. The pads face each other and flare apart downward. Fit each M5 screw from above with one washer on each outside face and a nut below. Use an open-ended spanner from the outside under the flange. A long socket from below can foul the slope. Set the two inside flange edges parallel and centred under the bridge at G = 18–66 apart. Measure at both ends.
3. Fit and remove the empty saddle in small steps. Set the final spacing off the couch and lock the four bolts. Tightening them locks the slides, it does not draw the panels together. Install with the long half of the bridge toward play. The post sits 35 behind the seam centre so the phone sits close to the crest.
4. Use the 32 × 6 slots at the bottoms for a removable anti-lift strap. Secure a webbing end through each slot with a proper return loop. Join the ends by routing the webbing beneath an accessible fixed furniture section, clear of mechanisms, seams and circulation. Use a soft barrier at contact points. Take up slack gently. Keep the buckle away from people and fabric. Do not leave a hanging loop. If no safe route exists, the upholstery rocks, or the pads grip only at one edge, use the floor base.
5. Recheck seam clearance and both pads with the dummy. Keep this seat unoccupied. Remove everything after play, and inspect for pressure marks.

## 05 · Fit the floor sled

![Low base from behind with long tongue pointing under the sofa](images/joint.png)

The tongue goes **under** the couch. The phone and lens remain **outside** the upholstery. The 148 × 212 plate has a 4 thick tongue. Test with the thin end of the gauge, whose five steps measure 4, 6, 8, 10 and 12. Check across the whole footprint and full insertion depth including any sag. Allow at least 2 of free space above the plate plus the thickness of any grip layer. For a 1 mm sheet aim for 7 or more. A thin gauge at the edge cannot verify hidden obstructions.

Start with **100 under the sofa and 112 projecting**. This places the pivot 36 ahead of the front face. Keep all of the phone, hardware, base corners and cables out of walking routes, ball impact and the player's reach. Fit a full high-grip underside and check the base lies flat. Do not place furniture weight on the plate or trap it under a moving footrest. If the gap is insufficient, use it free-standing only in a protected recess where a slide or trip is excluded.

Begin at **15–20° up**. The illustrated 158 × 76 × 12 phone's camera island centre is about 113 above the floor at level and 128 at 20° up before the grip sheet. A shin close to the lens can hide the ball, and a steep view can lose the top of a kick. Move laterally away from the laptop's line of sight. Check the actual frame for couch fabric, glare, legs and the full arc. Keep the phone farther from play if it cannot see the apex.

## 06 · Acceptance before play

Use a soft catch surface with people clear. Try an inert dummy of the **same dimensions, mass and centre of gravity** as the cased phone before loading a device. Check each jaw for outward slip and lift, strap migration and pivot drift at both intended extremes. Test a gentle bump from each side and a full session's duration under supervision. Mark the initial positions. Any movement, rocking, fabric damage, bowing, heat, cracking or loss of grip means stop and unload. Repeat after any adjustment or impact. No load or impact rating is claimed.

With the fitted phone, check the live preview while a helper moves the blue ball from floor to knee height and above, across the frame and behind each leg. Verify the second view sees the ball when the first loses it. Keep the devices out of the kick zone. Recheck straps and nuts every session. Never use these printed bases, holder or straps overhead.

## Source and rebuild

Node.js 24 and the pinned dependencies in the lockfile reproduce the package. From this directory use `npm ci` once if dependencies are missing, then `npm test` to regenerate the print files and checks. Run `npm run build` for fresh illustrations, guide and ZIP as well.

Edit the dimensions in `geometry.mjs`, the device and hardware references in `assembly.mjs` and the high-position model in `upper.mjs`. Export and checks live in `export.mjs` and `check.mjs`. Rendered views use `illustrate.mjs` and `scenes.mjs`. Changing parameters can invalidate fit, related dimensions or guide text. Recheck and revise them together. The original measurements and photos are approximate. No files outside the mounts project are needed.

