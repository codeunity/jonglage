# Downview · CAD checks

See [PARTS.md](PARTS.md) for readback of both mesh formats, single-shell topology and bed placement.

- 380 horizontal sections at 0.2 mm layer centres. Every new island overlaps the preceding section. Check counterbore bridges in the slicer.
- 4877 solid intersection checks, tolerance 0.0001 mm³. Includes the 8 size extremes, a 36 × 35 × 6 camera island centred 21 from the end and 19 from the side, pads, hardware, a level reference edge and end blocks. End block fit also tested for every whole mm length. Nearest example island-to-tray clearance 3.50 mm.
- Four M4 × 30 fasteners. Tested Ø7 × 4 heads, Ø9 × 0.8 washers, Ø8.1 × 5 nut envelopes, Ø6 driver and Ø11.5 socket access. Top of thread is 37 mm above the base. Nominal projection beyond the nut is 2.2 mm.
- The 60 × 94 optical bay clears the tested 50° half-angle cones from a 3 mm pupil at the four corners of x = 8–46 and y = ±36, at z = 7. Minimum theoretical edge clearance 0.16 mm. This narrow worst-case margin requires live testing. The calculation ends at the underside. The real panel, outer enclosure, window, focus, glare and distortion are separate.
- Uniform-solid centroids from signed tetrahedra, measured from the phone’s camera end. Tray 107.4 mm, lid 112.9 mm. A uniform phone would centre at 68–90 mm. Relative to the 55 mm edge mark the smallest uniform phone has 13 mm of static inward margin. This is a geometric comparison only. Real weight distribution, panel motion, cable pull and impacts can override it.
- These are fit checks. No slicing, printing, retention or impact test, material qualification, overhead rating or site approval has been performed.
