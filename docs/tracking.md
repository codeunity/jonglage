# Checking a change to Jonglage

## Desktop recording and transport checks

In the Rust app, **Rounds → Open folder** opens the local decision logs. Use the timestamps, score, view count and reason to inspect an unrecorded round. These summaries omit images and poses. For a reproducible test, use **Record**, stop it, and extract the tracking log from the ZIP under `recordings`.

Run `cargo run --release --locked -- --analyze TAKE.tracking.jsonl` to feed recorded camera observations into the native referee. The report uses the initial score and mode and excludes the saved automatic decisions. It does not recreate manual corrections or missed camera frames. Use the separate browser benchmark below for the original referee.

Run `node tools/transport.mjs TAKE.tracking.jsonl` to measure frame age and re-encode phone data. Supply additional files on the same command line to aggregate payload sizes. The report counts per-camera detector hits before the referee combines them. A stationary blue object can generate thousands of frames without a hit. Zero poses indicates missing scans, while an empty player list is still a scan.

Frame age is the time between frame capture and delivery to the scoreboard, including analysis, Wi-Fi and scheduling. A 95th percentile of 100 ms means approximately 95% of frames arrived within 100 ms. For a transport comparison record two sessions on the same devices at similar load, checking the transport label on each tile. The byte estimate excludes previews, stats, synchronization and packet headers. It cannot establish the latency of a different transport.

## Browser scoreboard

Open **3D view & replay → Tracking quality** to see how much of a view comes from measurements, how much is estimated and how much is missing. Faded figures are excluded from the average active player count. A shared point appears once across all cameras. These numbers include pauses. The feedback buttons score the decisions you reviewed. They cannot detect a missing call.

## Comparing the same session twice

Keep the ZIP option checked in **Record**. Stopping the recording downloads the video and its matching log together. Extract the `.tracking.jsonl` file for the benchmark. A backup is available under **Record → Download last log separately** until the next take or reload. Keep logs private because they contain person landmarks, clothing colors and estimated proportions. The benchmark reads a version 1 tracking log, uses no camera or microphone and has no npm dependencies.

Subtract the first row's `at` from timestamps to get milliseconds since recording started. Input rows preserve the original capture `time` and the laptop's processing time `at`. Camera numbers are local to the recording. New logs add the following diagnostic rows.

- `cameraStatus` reports frame and pose ages and performance once a second and on state changes. A null pose age means no pose packet has arrived for this view. A recent empty scan means the detector ran and found no people.
- `roundEnd` records the final score after any delayed landing correction, the reason and the event time. Compare it to the arrival time to measure how long confirmation took.

Save the first measurement before editing the browser modules. Use the same version of the tools on both runs. The following example assumes a log and optional labels in the ignored recordings folder.

```powershell
node tools/benchmark.mjs recordings/game.tracking.jsonl --labels recordings/game-labels.json --out recordings/before.json
# After changing the browser code, run the same input again.
node tools/benchmark.mjs recordings/game.tracking.jsonl --labels recordings/game-labels.json --out recordings/after.json
node tools/compare.mjs recordings/before.json recordings/after.json recordings/comparison.html
```

Open the HTML file locally. The comparison rejects mismatched input or label hashes. Use `--modules path/to/saved/public` to choose another copy of the tracking modules. Omit `--labels` on both runs for unlabelled footage. The benchmark still measures ball and player behaviour. Its output includes the count of point decisions, which can differ from a saved score after a late drop, a manual adjustment or Undo.

The `rounds` array reconstructs scores from replayed decisions with the same 140 ms landing correction as the scoreboard. Times are seconds from the beginning of the log. A null start or end marks an incomplete round. The replay starts from the recorded initial score for a live round and applies external reset commands. It does not reproduce manual score edits, Undo, exact browser scheduling or changes to the camera detectors. Those require a fresh recording.

To check resets, add a `landings` object with its own `windows` and `toleranceMs`, using the same structure as touch labels below. Mark first floor contacts in `points`. A second bounce belongs to the same drop. [The four-camera example](../tools/example-four-cameras.json) covers reviewed portions of a separate recording. Its `scores` are the supplied Team counts for reference. They have no effect on replay. The ±350 ms test matches the event time assigned to a landing, which can precede the actual reset by several frames or an entire hop.

### Marking touch times

Use seconds from the start of the video. Pick complete, disjoint stretches, including negative examples such as pickups. In Team mode mark only contacts that should earn a point. Leave out stretches you cannot interpret, record any inferences, and use fresh footage for an independent evaluation. Keep labels fixed between versions. [The touch example](../tools/example-touches.json) shows how to label a Team session.

```json
{
  "toleranceMs": 220,
  "windows": [
    {"start": 2, "end": 5, "points": [2.4, 3.2, 4.1]},
    {"start": 6, "end": 7, "points": [], "note": "Pickup"}
  ]
}
```

The [SoccerNet event evaluation code](https://github.com/SoccerNet/SoccerNet/blob/main/SoccerNet/Evaluation/ActionSpotting.py) matches events within a timing tolerance and avoids reusing detections. Here a sequence alignment maximizes one-to-one matches inside each window, breaking ties by minimum total timing error. The default ±220 ms accounts for reduced previews and asynchronous phones. Each unmatched call inside a window counts against precision. Each unmatched label counts against recall. F1 is twice the matches divided by the combined number of predictions and labels. Times outside the windows do not enter these scores.

## From images to a scoring decision

The [pass synchronization study](https://pmc.ncbi.nlm.nih.gov/articles/PMC10518005/) uses both player distance and changes in ball motion. [Maksai et al.](https://www.cv-foundation.org/openaccess/content_cvpr_2016/papers/Maksai_What_Players_Do_CVPR_2016_paper.pdf) apply different constraints to airborne motion and possession. Jonglage uses short, local tests that work on incomplete camera views. The referee looks for a swing, a supported reversal, a clipped high return or a pass behind a player. A projected stationary shoe is weak evidence when another limb swings toward the ball.

For the additional hidden-contact test in [motion.js](../public/motion.js), take at least three measurements spanning 90 ms on either side. Use the apparent radius as a local scale. Subtract the image-space gravity term from vertical coordinates, then [fit lines by least squares](https://www.itl.nist.gov/div898/handbook/pmd/section4/pmd431.htm) at the actual sample times. The two fitted arcs share acceleration. With initial separation d and relative velocity v, their closest approach is at time `−dot(d,v) / dot(v,v)`. Check the time inside the gap, the residuals, lateral reversal, descent and upward departure. For gaps above 500 ms the fitted arcs must meet within one apparent radius. This test rejects gaps above one second and requires nearby unambiguous player evidence. Team attribution and foul checks still apply.

## From camera observations to a drawing

- **Gaps.** [TrackNetV3](https://people.cs.nycu.edu.tw/~yushuen/data/TrackNetV3.pdf#page=3) separates detection from correction of masked positions. Here deterministic geometry fills short gaps. A prediction cannot validate another prediction. Measured approach and departure must agree with the arc for gaps up to 330 ms. One-sided velocity support is allowed only up to 185 ms with elevated endpoints. Camera changes, cuts and reported contacts block the fill. The new positions are explicitly estimated and have zero detector confidence.
- **Ball path.** [Robust local regression](https://www.statsmodels.org/stable/generated/statsmodels.nonparametric.smoothers_lowess.lowess.html) and its [residual weighting implementation](https://github.com/statsmodels/statsmodels/blob/main/statsmodels/nonparametric/_smoothers_lowess.pyx) informed the two passes in [reconstruction.js](../public/reconstruction.js). In room coordinates, up is positive. Fit a straight line to `y + 9.81 t² / 2` with t in seconds relative to the exposure. Downweight inconsistent positions on the second pass, with extra allowance for uncertainty along depth. Short irregular intervals get a final velocity consistency check. Separate fits at contacts preserve kicks. Depth adjustments require an aligned camera ray and a sufficiently distinctive, compatible limb.
- **Live motion.** When a late phone observation arrives, its original timestamp can nearly coincide with a previous forecast. Give the rendered step enough time to respect the shared tracker's speed limit. A position and velocity observer absorbs revisions to the immediate past. With pole p set from speed and elapsed time, the position gain is `1 − p²` and the velocity gain is `(1 − p)² / dt`. It clears on a lost ball or changed view. These display estimates do not feed scoring or optical calibration.
- **Players.** [Casiez et al.](https://gery.casiez.net/publications/CHI2012-casiez.pdf) and the [MediaPipe implementation](https://github.com/google-ai-edge/mediapipe/blob/master/mediapipe/util/filtering/one_euro_filter.cc) use a cutoff that rises with speed. [Athlete](../public/athlete.js) filters the hip centre and relative joint offsets separately, sharing a cutoff across axes. The [sports pose work by Bridgeman et al.](https://personalpages.surrey.ac.uk/jean-yves.guillemaut/publications/19/BridgemanCVsports19.pdf#page=5) motivates checking left/right consistency. Shoulder and pelvis axes help identify swaps. A soft constraint on limb lengths reduces stretching when a phone takes over. The association code also checks for camera bias and avoids merging established teammates after a brief overlap.

## Keeping players separate across cameras

The combined view can lose a player even when two cameras still have good poses. Their estimates of depth may put two teammates at almost the same spot. [Zhang et al.](https://openaccess.thecvf.com/content_CVPR_2020/papers/Zhang_4D_Association_Graph_for_Realtime_Multi-Person_Motion_Capture_Using_Multiple_CVPR_2020_paper.pdf) discuss matching across both time and views. [OCMCTrack](https://openaccess.thecvf.com/content/CVPR2024W/AICity/papers/Specker_OCMCTrack_Online_Multi-Target_Multi-Camera_Tracking_with_Corrective_Matching_Cascade_CVPRW_2024_paper.pdf#page=5) uses evidence from a single view to constrain matches across cameras.

In [fusion.js](../public/fusion.js), a camera that repeatedly saw two people at the same instant gives evidence that they are distinct. Keep that evidence for 20 seconds, or longer while both original tracks remain continuous. A camera's repeated simultaneous counts help flag a possible duplicate. A fifth player can still join. Estimates used to soften a camera handoff cannot establish contact with the ball. A single view can supply a pose while another supplies a missing joint at nearly the same instant.

### Choosing a view

The Combined view checks up to 128 frames to find an initial angle that reduces overlap and keeps bodies inside the canvas. A live session can open before any detections arrive, in which case it starts from an elevated side view. The camera stays put as players move. Drag to rotate, use **Top** for an overhead view, or double-click to choose a new starting angle from the available frames.

### Rebuilding a reviewed replay

Use [rebuild-players.mjs](../tools/rebuild-players.mjs) only for a fixed setup with known camera poses and a unique, manually reviewed outfit profile for each person across all cameras. Match the entire profile exactly. For a reused camera number, provide the profiles in chronological order with `from` times in milliseconds. Automatic colour samples and two people given an identical profile cannot establish identity this way.

```powershell
node tools/rebuild-players.mjs recordings/original.json --session 5 --reviewed-outfits --out recordings/rebuilt.json
```

The tool writes a new archive. The selected combined view uses the original exposure times, estimates phone offsets from paired observations, and checks for range errors against earlier and later readings. It preserves ball samples, calls, and individual camera frames. It translates existing player numbers on calls and leaves unresolved calls alone. A faded figure has no current measurement. A nearby return can support a short interpolation up to 2.6 seconds between observations.

An optional `--observations FILE` adds poses from a reviewed second pass. Its JSON array follows the camera order, starting with the reference. Each entry is either `null` or an object containing the camera's `name`, extra `outfits` keyed by unused local IDs, and `frames` with existing timestamps and additional players. This affects only the combined view. Keep the file private with the source archive.

## Reading the numbers

The runner replays packet arrivals at 30 ms processing intervals, with the local calibration solver. It samples both simulated live output and full replay at 25 ms intervals. It cannot reproduce worker scheduling, the state preceding a mid-round start or every manual correction. Playhead delay is the difference between the simulated clock and the position being displayed. It excludes screen and encoder latency.

- **Ball motion** uses the length of the change in the velocity vector between adjacent samples. P95 is the 95th percentile, in metres per second. Impacts really do change velocity. Read this alongside speed, coverage, excessive steps and contact alignment.
- **Withheld positions** hide isolated confident fused observations and subsequent forecasts. The same selection rule applies on each run. The percentage within 20 cm uses all tested positions as its denominator, including unfilled ones. The median error covers only recovered points. The fused observations already contain camera filtering. This measures consistency with the tracker. Absolute accuracy would require an independent reference.
- **Contact alignment** measures the distance to the closest visible head, shoulder, hip, knee, ankle or toe landmark at a marked touch. Missing balls cannot count toward the within-50-cm total. A different player can happen to be close.
- **Player stability** uses hip displacement from a time-interpolated line through adjacent observations and the change in lengths of upper/lower arm and leg segments. Real accelerations contribute too. Check raised-leg frequency and visible ankles to guard against suppressing kicks. Four-person occupancy includes faded figures and is useful only when four players took part. A repeated ID after loss can still represent the wrong person.
