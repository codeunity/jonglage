# Jonglage

Jonglage counts touches as players juggle a blue ball. The laptop hosts the scoreboard and can combine its camera with phones on the same local network.

## Run locally

On Windows double-click **Jonglage.cmd**. The launcher builds the Rust host with Cargo if available, or runs an existing release binary from `target/release`. The app needs the `public` directory and runs without Node.js. Install a recent Rust toolchain for the first build.

From the project directory, run

```sh
cargo run --release --locked
```

Open [the scoreboard](http://localhost:4173/). The laptop endpoint listens on loopback. The phone endpoint listens on one LAN address. Use `PORT` and `PHONE_PORT` to change the defaults. If migrating an existing Windows firewall rule, point its program filter at `target\release\jonglage.exe` and preserve its private network and subnet limits.

## Play

- Enable a camera and keep the players, ball and floor in view. Toss the ball or lift it with a foot to begin.
- **Team** counts a touch when the player changes. **Solo** counts each legal touch.
- Floor and hand calls save the score and reset the round. Use **Undo** to correct a mistaken call. A late roll-in can reset silently. Automatic floor sounds have a 5-second cooldown, extended to 15 seconds for rounds without a point.
- After three seconds without confirmed ball motion in any camera, Jonglage saves the round silently. A countdown appears during the last two seconds. Frozen blue patches and single-frame sightings do not keep a round alive. The timer pauses if every camera stops sending frames. A manual start or an undo needs fresh ball motion before the timer can start again.
- **Reset round** saves the full score immediately. **Undo reset** restores it until the next round starts. A ball held after an incoming pass can trigger a hand call. A pickup after a longer interruption can end play quietly.
- For hands-free resets, choose **Voice reset → Enable microphone** on the laptop. Once it says **Listening**, anyone can say “reset” during play. No voice training is needed. A double chime confirms the reset through the selected speaker unless muted. Preview it in **Sounds**. Similar words can trigger a reset. Choose **Undo reset** before the next rally to restore the score. Click **Listening** or hide the tab to stop the microphone.
- Scores use the recorded German voice. Open **Sounds** to test a score, choose a speaker or select a hand call. Each groin hit plays one of four reactions at random.

| Key | Action |
| --- | --- |
| M | Toggle game audio |
| + / − | Correct the score |
| F / H | Call a drop or hand touch |
| R | Save and reset the current round |
| Space | Pause, resume, finish or save, as shown on the scoreboard |

## Add phones

Join the same Wi-Fi and scan **Add phone camera** on the laptop. Each phone uses HTTPS on port 4174. The server generates a self-signed certificate and a new pairing token on startup. If the browser warns about the certificate, check the address against the laptop's pairing dialog. Scan again after restarting the server.

If the phone cannot connect, check that the network allows devices to communicate and that the laptop allows incoming TCP traffic on port 4174 from the office network. Set `LAN_IP` before starting if the app chooses the wrong network adapter.

After starting each phone, tap **Dim & lock controls** to darken the page and block accidental taps. Tap **Unlock controls** and then confirm within three seconds. Keep the camera page in the foreground. This mode leaves the phone itself unlocked. The app asks the browser to prevent automatic sleep, but the phone can decline or release that request. Pressing the power button or leaving the page pauses the feed.

## 3D view and camera placement

Open **3D view & replay**. With at least two cameras, **Combined** opens by default. Keep the cameras still and play where their views overlap. Jonglage uses matching ball movements and visible players to learn camera positions automatically. The alignment badge shows how many views share a coordinate system. If it stalls, move the ball across the area where both cameras can see it. Scoring can still use each camera's independent observations while alignment is pending.

Drag to orbit or choose **Top** to see where each aligned camera sits and which way it faces. The laptop normally defines the room origin. Each player gets a shared number, and a blue ring indicates sightings from multiple cameras. Faded figures show estimated positions during short gaps. A long occlusion, two similar players crossing, or moving the reference camera can change a number. Only reliable associations at a measured contact can affect team scoring. Estimated poses never create points.

The scoreboard keeps running while you pause and step between decisions. Each camera and the combined room keep 30 seconds of positions in memory. Switching angles preserves the selected moment. Live motion follows each player independently. Replays use the capture times of individual poses and ball sightings to animate between observations, including when a camera repeats a frame.

The live 3D view buffers an additional 95–210 ms beyond estimated delivery time so the ball and slower pose results can be drawn at the same instant. Video and scoring run independently. Neutral figures use numbers to identify players. Use **Top** when a kick looks right from the front but the ball appears to turn in midair.

### Automatic ball calibration

Leave the cameras still and play normally. A few passes in different directions and at different heights help more than repeated bounces in one place. Each phone learns its position relative to the reference camera independently. Look below the 3D view to see which phones have calibrated, how many paired sightings they used and the estimated timing adjustment in milliseconds. **Triangulated** marks a ball position supported by intersecting camera rays. A phone can still contribute via floor alignment while it learns.

The recording header shows how many cameras share the room map. **Floor only** means the phone can help place players while Jonglage learns the camera geometry needed to estimate the ball's depth. In review, a late phone observation can refine the position at its original capture time. This does not move the live ball backwards or change a score.

The laptop uses a background worker to compare the ball's vertical motion across cameras and check for a residual timing offset of up to 300 ms. It pairs measured image coordinates, estimates the phone's 3D position, yaw, pitch, roll and relative focal length, then checks the result against sightings excluded from the fit. The solver needs at least 24 pairs spread over 2.1 seconds and two consistent solutions with fresh observations. Frozen frames, small movements in one direction, occlusions and nearly parallel views can prevent a reliable solution. A rotation resets the camera. Persistent disagreement discards a stale solution and starts learning again.

This follows the idea of using the ball as a moving calibration target in [Miyata et al.](https://openaccess.thecvf.com/content_cvpr_2017_workshops/w2/papers/Miyata_Ball_3D_Trajectory_CVPR_2017_paper.pdf). Jonglage estimates scale from the ball's apparent radius and assumes a centred lens with an approximate reference field of view. Lens distortion and absolute scale remain uncertain. The timing adjustment applies to matching ball observations only. It never rewrites the clocks used by the referee. The worker receives numeric observations and keeps no images.

### Reading a reconstruction

Open **3D view & replay → Tracking quality** to check measured, estimated and missing ball positions, the average number of active players and the point, repeat and unclear calls. The live figures cover the recent buffer. Saved views use the whole replay. [Compare two builds on the same log](docs/tracking.md) for a timing-based touch check, player stability and ball motion measurements.

A dashed ring marks an estimated ball. The live view can follow a short gap for up to 180 ms using recent measured motion. Replay can also fit a short arc through a gap of up to 330 ms when the approach and departure agree. A phone with uncertain depth can supply a direction when the ball is hidden from the laptop. Display estimates never award points, reset a rally or train camera alignment. When players overlap, a faded figure can stay visible for up to 3.5 seconds while the nearer player blocks the view.

Recording keeps a separate 3D replay per angle and a tracking log in this tab until the next recording or reload. Click **Stop** to download the video. A safety timer stops recording and downloads it after **15 minutes**. To save the log, reopen **Record** and choose **Save tracking log**. The optional JSON Lines file includes player poses, shirt color samples, ball observations, scoring decisions and score changes. Treat it as private. Subtract the first row's `at` from timestamps for milliseconds since recording started. Camera rows identify the view and its dimensions. Input rows carry the original capture `time` and laptop processing time `at`.

The log and video share a start timestamp. The log includes camera alignment changes and periodic calibration details, direct triangulations, delayed stereo matches and the source of each reset. Save both files to distinguish a missed sighting from a late packet or an incorrect decision.

Place the laptop far enough back to leave visible floor under the closest player's shoes and space above high arcs. Place a phone roughly a quarter turn around the group, looking across the playing area. A diagonal view can separate players who overlap in front of the laptop. Both screens give guidance for cropping, sideways views and obstructions. Start with a clear view of several standing players.

The 3D view uses estimated joint depth relative to the hips, apparent torso size, shoe positions and ball radius. It assumes a 51 cm torso and a ball radius of 8.2 cm for display. The laptop estimates rotation, scale and translation on the floor plane for each additional camera. It aligns observations by capture time, rejects inconsistent matches and rechecks the fit during play. Changing a phone's orientation restarts alignment for that view. Pale limbs include inferred or recently lost positions. The ball trail breaks at gaps. The reconstruction cannot establish exact distances or prove a contact.

**Depth adjusted** means the renderer found a likely contact and a compatible limb close to the camera's line of sight. It corrects the ball's estimated distance along that direction and gradually blends the change into the surrounding flight. Ambiguous players and stale landmarks can veto a correction. The renderer fits short segments of free flight separately around impacts, an approach informed by [research on soccer ball trajectories](https://strathprints.strath.ac.uk/29273/).

[MediaPipe's 3D landmarks](https://developers.google.com/edge/mediapipe/solutions/vision/pose_landmarker?tab=Web) use the hips as their origin. Player positions in the room remain approximate even when the ball is triangulated. Save the tracking log alongside video to preserve per-camera timestamps when investigating timing errors.

Ball confidence is current. The other bars show independent evidence for the displayed decision. Reviewing calls with **Yes** and **No** saves feedback locally. After five reviews of a category, the panel estimates its chance of being correct with add-one smoothing, `(right + 1) / (reviews + 2)`. This depends on which calls you reviewed and cannot measure missed touches.

An optional `recordings/latest.json` holds a locally reconstructed session. [Open replay](http://localhost:4173/#replay) loads this file without starting cameras. From a live view, choose **Open saved replays…** in the camera menu to load it on demand. Only the laptop can fetch it. It is ignored by Git. The app expects a name, foot and ball coverage percentages, time-ordered frames from `Room.step` and decision events from `Referee.onDetection`, with times in milliseconds. Optional individual views in `angles` and the shared `combined` view use the same event list and time axis. Each has a name and a list of frames. The optional `archive` array holds older sessions in the same format, each with its own timeline.

Use the recording buttons to switch sessions, then select an individual camera to inspect an angle. A link such as [#replay/1/59.167](http://localhost:4173/#replay/1/59.167) selects the first recording and seeks to 59.167 seconds. Session numbers follow the current file order, starting at 1. The combined view opens when available.

## Processing and development

The Rust host handles local files, TLS, pairing and phone relays. Each browser runs the Rust WebAssembly ball detector on its own CPU, with a JavaScript fallback. The largest edge is 480 pixels. MediaPipe pose and obstruction models use the CPU. Wide laptop frames on devices with at least six logical processors use two overlapping pose scans in parallel. When scans take over 50 ms, laptops reporting at least 12 logical processors and 8 GB of memory can process a second frame concurrently. Busy workers skip frames and discard late results.

Phones use one pose scan per capture. In portrait mode the scan follows the visible players to keep distant limbs large enough to detect and regularly checks the full frame for new players. Ball detection still covers the full image. Phone tracking carries capture times independently of preview decoding.

The laptop browser scores touches and renders the 3D view with Canvas 2D only while open. Hardware acceleration depends on the browser. The app does not force a particular GPU. Live timing shows camera frame rate, smoothed ball processing time including pixel capture, pose throughput and latency, and age of the latest tracking frame.

Run `cargo test --locked` for the host and `node --test` for optional browser logic tests on Node 22 or later. A prebuilt detector is included. To rebuild it on Windows, run

```powershell
rustup target add wasm32-unknown-unknown
cargo build --manifest-path tracker/Cargo.toml --release --locked --target wasm32-unknown-unknown
Copy-Item -LiteralPath tracker/target/wasm32-unknown-unknown/release/tracker.wasm -Destination public/tracker.wasm
```

## Data and assets

Camera analysis runs locally. Phones send tracking data and previews to the laptop. History and preferences stay in the browser. Recording is optional and saves a silent video locally. Get everyone’s permission before recording. Some browsers need microphone permission to list speakers. Jonglage closes that stream immediately. Voice reset uses a separate microphone stream while enabled. The [local keyword detector](public/voice/NOTICE.txt) loads on demand. No audio or voice profiles are saved or uploaded.

See [audio credits](public/audio/credits.txt), [voice notes](public/audio/voice-notes.txt) and [MediaPipe notices](public/mediapipe/NOTICE.txt). Redistribution rights for some audio excerpts are unverified.
