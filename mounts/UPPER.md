# Jonglage • Concealed upper camera

**Print one `upper-fit-gauge` for a handheld survey. Remove it immediately.** There is no printed load path overhead. The proposed installation uses a fixed metal receiver behind the fascia. The entire metal drop, head, phone and both safety lines come down together after play. Only the receiver and approved secondary anchor points remain hidden.

The photos show a narrow strip near the AC and a projecting clock screw. They cannot establish structural capacity, the locations of services or even the clear depth along the whole strip. Exclude the clock screw, fascia and AC trim. Have facilities check the actual supporting structure, connections, hidden electrical and refrigerant lines, drains, air path, condensation, maintenance access and local workplace requirements before any work. No suitable verified structure or complete approved hardware system means **use the low mounts only**.

## Survey the recess

1. Print at 100% in PLA or PETG, flat back on the bed, recessed lettering up. Use a 0.4 mm nozzle, 0.20 mm layers, 3 walls, 4 top and bottom layers, 15–25% infill, no supports. Check the flat frame width of 80 mm and overall length of 220 mm with a ruler. Discard a warped or incorrectly scaled print.
2. With the area below closed and safe access arranged, have facilities hold the gauge perpendicular to the length of the fascia, arrow pointing into the room. Rest the wide top lightly against the proposed mounting plane. Align the graduated edge with the **inside** front face. Do not insert it into AC equipment or force it past obstructions.
3. The 80 × 80 mm upper frame checks one slice of the pocket. Repeat over the full planned receiver width, anchor areas and insertion path. Measure depth separately. Verify that even the open areas of the frame are clear. A 100 mm pocket has 20 mm spare behind the gauge. The large window represents 60 mm of receiver depth. From the top edge down to the window bottom is 45 mm including the 5 mm rail. The two short centre marks show the proposed drop axis 40 mm behind the face.
4. Read the actual distance from the mounting plane to the lip on the 80–120 mm scale, one tick per 5 mm. If hidden, transfer the edge level with a straightedge and pencil mark, then read it below. Measure directly if outside the scale. The round opening marks the target **height** of the phone centre, 200 mm below the mounting plane. The arrow shows 25° below horizontal before turning into the room. Neither opening is a fixing point. Take the gauge down.

## Side view and fit targets

All dimensions are in mm. The assumed wood underside is the zero for vertical measurements. The inside face of the fascia is the zero for front-to-back measurements.

```text
 back of recess                                  room →
         100 nominal depth
      |<---------------------->|   mounting plane
      +------------------------+--------------------   0
      |      [  receiver  ]    | fascia
      |      [_____↓______]    |                       45
      |            |           |
      |            |           |_____                100 nominal lip
                   |           .
                   |           .
                   +---head----●  ↘ 25°              200 centre
                   |<-- 40 --->|
                    offset toward room
```

Ask the installer to centre the receiver 40 mm back. Allow 10 mm between the inner face and the receiver front, 60 mm for the receiver and at least 10 mm behind it. These are geometric targets. Operating the lock, routing the restraints, allowing tool access and respecting fastener edge distances may need more space. The 200 mm dimension includes the receiver, connection, drop and head. Select the length from the assembled drawing.

**In play.** Begin around 30° sideways from straight out and 25° down, with the rear camera facing play. Use a rated offset head below the lip to bring the phone centre 40 mm forward of the drop axis. A centred 180 × 95 × 25 mm *outer* box around the complete phone, case, secondary capture and cage gives the following static bounds at that aim and zero roll.

| Clearance at a 100 mm lip and 100 mm depth | Calculated mm |
|---|---:|
| Lip to highest cage point | 51.7 |
| Rear wall to closest cage corner if wall continues below lip | 27.8 |
| Projection into room from inner face | 72.2 |
| Overall space along fascia | 187.3 |
| Lowest cage point below mounting plane | 248.3 |

Without the 40 mm offset, that cage would overlap a continuing rear wall by 12.2 mm. Include the offset moment in the engineering review. Check the entire installation and adjustment sweep with the actual drawings, including the arm, locks, tethers, lens bulge, attachment eyes and hands. The table covers only the box. Larger cages and pouches, different angles or taller fascias need recalculation. The upper phone fit is limited by the actual rated equipment.

**After play.** A fitting can sit above the lip and still show from underneath. For the proposed 60 × 45 receiver and an eye 900 mm below the mounting plane, the sightline to the lower rear corner crosses the fascia about 92 mm down at 1.2 m away, just behind a 100 mm lip. At 0.6 m the line crosses 134 mm down, so the fitting may show. Check all remaining fittings from normal standing and seated positions with a helper holding a full-size paper profile. Select a shallower fitting if necessary.

To recalculate from the project directory, edit the example values below. The function in `upper.mjs` uses mm and degrees. Negative clearances indicate conflicts. A positive `concealedBy` means the lip intercepts the sightline to that receiver corner in side view. Check anchor points and views around the ends separately.

```powershell
node --input-type=module -e "import {upperClearance} from './upper.mjs'; console.table(upperClearance({depth:100, lip:100, drop:200, forward:40, length:180, height:95, thickness:25, yaw:30, pitch:25, viewerRange:1200, eyeDrop:900}))"
```

## Equipment brief for facilities

Commission the assembly as one compatible system documented for overhead use in this orientation. No specific kit has been qualified here. A competent installer must verify all ratings for actual masses, directions, lever arms, connection loads, accidental impacts, possible arrest loads and the fixed structure. Keep the installation clear of play, likely ball strikes, heads, walkways and escape routes. See [DGUV Information 215-313, §§1.1–1.5, 2.3 and 3](https://publikationen.dguv.de/widgets/pdf/download/article/597) for overhead rigging principles in event and production settings and [BAuA ASR A1.8](https://www.baua.de/DE/Angebote/Regelwerk/ASR/ASR-A1-8) for German workplace traffic routes. Facilities determines the rules applicable here.

| Qty | Specification |
|---:|---|
| 1 set | Rated metal receiver and substrate-specific fastening system with anti-rotation and positive locking. Target ≤60 deep × 45 below the plane inclusive of retained hardware. Width along the strip and fixing pattern require site measurements. |
| 1 | Matched removable metal drop with a captive locking connection, engagement indicator and a lock accessible from below. Aim for ≤30 mm stem depth through the lip. |
| 1 | Compatible positively locking offset pan/tilt head rated for the inverted load and moment. Account for all adapters and retain loose pins. |
| 1 | Adjustable, padded metal landscape cage approved for this application. Require mechanical edge capture, end stops and a locked closure. Check every phone with its actual case and safety enclosure, including buttons, camera and heat dissipation. |
| 1 set | Rated assembly safety bond and locking connectors to a separate verified structural point, bypassing the primary receiver. Capture the drop, head, cage and anything separable, adding bonds where required. |
| 1 set | Independent rated phone enclosure or harness that captures the device even if the primary cage opens. Its own approved short restraint and locking connectors go directly to another verified structural point. Keep both paths free of sharp edges and slack, with no free fall wherever possible. |

A supplier's ceiling-mount wording alone does not establish a rating. For example, the [Doughty G1128](https://doughty-engineering.co.uk/products/baby-receiver-wall-plate/) is 100 × 100 mm and listed without a working load rating. Exclude it. The [Ergodyne 3760](https://www.ergodyne.com/squids-3760-water-resistant-phone-pouch-lanyard-attachment-point) illustrates a closed phone pouch with a separate attachment point. Its tool-tether rating alone does not approve it for this installation. A charging cable, adhesive tab, magnetic grip, loose wrist loop or the common printed cradle cannot serve as a safety restraint.

## Deploy and remove

1. Have the installer approve a written connection, inspection and removal sequence for the chosen system. Test operation at bench level first. Check the camera through any enclosure for distortion, glare, misting and overheating. Commission with an inert dummy under controlled conditions and an exclusion zone.
2. Before each session, inspect the fixed fittings, locks, bonds, cage and phone capture. Keep people out from below during work. With the assembly supported, engage both independent protections before transferring the load. Follow the manufacturer's sequence and visually confirm all locks. Avoid trailing charging leads.
3. Check live framing from a safe position. Put the lens end toward open space and confirm the fascia stays outside the whole frame. Keep the feet, ball apex and both sides of the player in view. Verify the low and high views cover each other's blind spots. Stop use after an impact, drift, damaged part or failed check pending inspection.
4. After play, clear the area, support the complete assembly, disengage the receiver per instructions and maintain both secondary protections until controlled removal. Lower the unit together. Leave only the approved concealed fittings. Store and inspect the hardware per the installer's schedule.

**Validation status.** The printed survey tool and the example bounding geometry were checked digitally. The photographs, calculations and gauge cannot validate the substrate, installed hardware, ratings, real camera field of view or the physical print.
