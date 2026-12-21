# Jonglage

Jonglage counts touches as players juggle a blue ball. The laptop hosts the scoreboard and can combine its camera with phones on the same local network.

## Native Windows app

Finish any active recording and close the previous Jonglage server console. Double-click **Jonglage.cmd**. It builds the Rust desktop app into `target/native` and runs it from `target/release/jonglage.exe` to keep the program path used by Windows Firewall. The laptop dashboard, sound playback, referee, camera processing, recording and 3D viewer run in one native app. The laptop opens no browser or local HTTP scoreboard in this mode. Keep the `public` directory alongside the launcher for phone assets, the pose model and sound clips.

The first build needs Rust for Windows x64 MSVC and internet access. Cargo verifies and caches the native [MediaPipe runtime](pose/NOTICE.md). Laptop capture and H.264/AAC recording use FFmpeg on PATH. Select **Start laptop camera** (**Start webcam** on compact screens) beside **Add phone**. To choose another webcam, open **Cameras** and select **Laptop input** while the laptop feed is off. Phone cameras work independently.

After the first build, run `powershell -File .\tools\install-windows-shortcuts.ps1` from the project directory to add Jonglage to the desktop and Start menu. Right-click **Jonglage** in Start and choose **Pin to taskbar**. The shortcuts open the installed build directly. Run **Jonglage.cmd** again after updating the source to rebuild it.

Open **Teaching** for optional [local learning and review](#local-learning-and-review). Standard play works without the teaching tools.

You can also run the desktop from the project directory.

```sh
cargo run --release --locked
```

Choose **Team** for player changes or **Solo** for individual touches. Use **+ / −** to correct a point, **F / H** to call a floor or hand, **R** to save and reset, **Space** to pause and **M** to mute. **Undo reset** restores the last nonzero round until the next point. **Sounds** remembers the Windows device name, mute state and reactions independently of browser storage. Browser speaker IDs cannot select a Windows device. Pick the output once in the desktop app.

The app opens fullscreen with the counter on the left and **Live 3D** on the right. Use **F11** or the top-right button to switch between fullscreen and a maximized window. **Esc** closes the current dialog or leaves fullscreen. The round clock starts on the first point and excludes pauses. Choose **Cameras** for all previews, laptop input selection and pairing. A thumbnail under the 3D scene opens the detailed timing for that camera.

The referee can call a low rebound, a rollout or a ball settling after a descent. A clear stationary landing needs several consecutive observations over at least 330 ms, or 500 ms without a visible shoe line. When the evidence is unclear, three seconds of live video without meaningful ball motion end the round. The loss timer pauses during a camera outage. Use **Undo reset** if a long obstruction caused a wrong call.

Hand calls require evidence of a catch or direct contact with a raised hand. A sharp overhead reversal can trigger the ceiling sound. Face and groin reactions need a scoring touch with nearby, recent player landmarks. Ceiling, face and groin sounds leave the round running. **Sounds** lets you try every reaction and the spoken score even while muted.

Select the results below the scoreboard, then **Open folder** for `%LOCALAPPDATA%\Jonglage`. Override the location with `JONGLAGE_HOME`. The app writes `decisions.jsonl` for calls and reasons and `timing.jsonl` for a camera summary every five seconds while cameras are connected, even with recording off. Each log rotates at 2 MiB and retains one previous segment. These logs contain no video, audio or player poses. Settings, round scores and pairing credentials live in separate files. Keep the app data directory outside your checkout. The identity file contains the TLS private key and the secret used to authenticate paired devices. Logs, replay exports and recordings can contain information about players and devices.

**Replay → Sessions** groups recordings by local date and start time. Use **Video** for recordings with video, **Auto** for every automatic tracking log or **All** for the full library, including earlier imports. In All, expand **Show short auto-saves** to include tests under 30 seconds. Drag a Jonglage ZIP or `.tracking.jsonl` onto the window to open it. **Live buffer** holds the last 30 seconds per camera across score resets. Pausing captures all angles for review. Scoring continues while you watch.

**Rounds** lists the time and recorded touch total for each round. Click one to play it, use **Prev round** and **Next round** or drag the timeline to seek. Space toggles playback, Left and Right seek five seconds, Shift with Left or Right steps one sample, and Home and End go to the ends of the recording. Each recording starts at 0:00. Switching angles keeps the clock and playback state, including when a camera joined late.

**Combined** reconstructs one ball and one set of players in a shared 3D room. Hover over the line below the angles to see which cameras supplied the ball and the players at that instant. **Compare** plays the separate angles in a grid on one clock. Select a camera to inspect it alone. Switching views preserves the current moment and score.

The line under **Combined** counts active cameras, views supporting the ball and players supported by two or more views. Two cameras can see different players. Even when a pair sees the same player, the app may estimate an obscured joint from one camera. A session with a room covering its start and end opens in Combined. Other multi-camera sessions open in Compare.

Live and recorded players have plain faces with hair. The tracker estimates body motion and clothing, without inferring facial features. The office uses diffuse light and soft contact shadows beneath players and the ball. The blue line shows the ball's height above the floor.

**Calibrated room** uses the camera measurements saved at capture time. For a recovered recording, **Estimated room** uses camera positions fitted offline from shared ball motion. Distances and player positions can be off. Starting a new player track requires two matching views. A single view can carry it briefly. Some portions of a recording may have only separate angles. A previously combined browser import has no per-frame camera list.

Keep each recovered recording beside its matching `.estimate.json` file (for example `game.zip.estimate.json` for `game.zip`). The desktop checks the recording start, byte length, camera names and geometry when loading it. Embedded calibration takes priority. These estimates affect only playback. They never update live calibration, scores or the 3D audit. For new games use **Calibrate room** before recording. Calibration applies to future captures and does not recreate old camera positions.

**Replay → Auto-save tracking** is on by default. It keeps ball positions, player poses, clothing colours and scoring decisions locally without video or sound. You can turn it off at any time and the app remembers your choice. The app creates a new log in `%LOCALAPPDATA%\Jonglage\recordings` for each session and every 15 minutes of continuous use. Files stay there until you remove them. A green dot by Replay indicates active tracking storage.

**Record** lets you choose **Video + mic** or **Video only**. Check the input name and get everyone's agreement before you press **Start recording**. The app prefers a single recognized built-in microphone, remembers a manual selection and asks you to choose again if that device disappears. It never uses the phones' microphones. The **Mic** indicator appears when the laptop receives audio. Muting game sounds leaves the microphone on, which lets you call out counts without the app's voice in the recording.

Stop manually or let the recording finish after 15 minutes. The ZIP holds a camera mosaic in MP4 format and the matching tracking log. Extract the MP4 to hear the room audio alongside the live score. The 3D viewer reads only the tracking data. Audio never controls scoring or resets. The ZIP takes over from auto-save during capture. Auto-save resumes with the next observations and never records video or sound. If audio fails, the app warns you and keeps the video and tracking data.

### Calibrate Live 3D

1. Follow the [printing and setup guide](calibration/README.md). Print both pages of the [A4 board](calibration/Jonglage-A4.pdf) at 100%, mount them back to back on something flat, and check the size with a ruler. The optional [3D-printed feet](calibration/Board-foot-6mm.stl) hold a board upright. Use the [camera layout](docs/camera-layout.html) for the intended play centre.
2. After an update, reload each phone page once. Connect two to four cameras, finish any active video recording and select **Cameras → Calibrate room**. Pause play, choose the cameras and follow the prompts. The first setup needs ten close views per lens and ten room placements shared between cameras. The laptop feed changes resolution only if you include an already running laptop camera.
3. Use **Check and save**, then press **Space** to resume play. The wizard checks two placements that were excluded from fitting. Repeat the room placements after moving a camera. Matching lens measurements are reusable. Switching lens, orientation, zoom or capture mode can invalidate the saved profile.

The wizard runs OpenCV locally during setup. It removes its temporary stills on success, discard or normal exit. The current calibration lives in `room-v1.json` in the app data folder. New recordings include per-camera geometry and packet arrival times so replay can use the measured room even after a later recalibration. A camera profile identifier and setup photos are never copied into a recording.

**Auto** prefers the calibrated **Room** view. Drag to orbit, scroll to zoom, double-click to reset or select **Top**. The room uses a shared 350 ms presentation delay for the ball and players. A solid ball comes from multiple observations. A ring alone marks an estimate from one view or a short gap. Sustained disagreement prompts a calibration check. Player identities and clothing persist through short occlusions and ordinary score resets. A new session learns the outfits again. The referee keeps running independently. Display estimates cannot score a point, play a sound or reset a round.

Select an individual camera to inspect its local estimate. Older recordings retain their existing angles. **Auto** uses a live camera when room data is unavailable. The default laptop view assumes its usual desk position. Uncalibrated phones use a grid. Toggle **Office** during replay to hide the room.

The desktop requests the high-performance GPU on Windows. **Help** shows the actual OpenGL adapter and opens Windows graphics preferences. The 3D pass has its own adaptive resolution and depth buffer. The scoreboard stays at display resolution. Set `JONGLAGE_PAINTER_3D=1` before launch to force the compatibility renderer. Run `target\release\jonglage.exe --gpu-info` to print the adapter without starting a camera or network listener. The timing log includes UI update cadence, recording state and the room's measured, estimated and missing frame counts over the latest 150 samples.

Recheck raw observations locally with `cargo run --release --locked -- --analyze path/to/take.tracking.jsonl`. Extract the tracking file from the ZIP first. The command prints calls and scores without opening a camera or a network listener.

For round-by-round comparisons, use the [replay audit](docs/room-audit.md). The optional 3D referee runs in parallel and makes no live score or sound changes.

## Pair phones and check the connection

1. Connect the laptop and phones to the same Wi-Fi. Open your phone shortcut or use **Add phone** beside the camera previews to show the address and QR code. Check that the address matches the laptop. The HTTPS certificate is self-signed.
2. Tap **Start camera**. If the shortcut opens in an unfamiliar browser, tap **Connect to laptop**, then **Allow phone** on the laptop dashboard. Only approve requests from your devices. Requests expire in one minute. After approval, tap **Start camera** and allow camera access. Save the page with Chrome's **Add to Home screen**. Keep the page in the foreground during play.
3. Select a camera tile to enlarge its preview and see the frame rate, timing and player status. **QUIC** means the laptop is receiving WebTransport datagrams. **WebSocket** means the reliable fallback is in use. A fixed marker can be a stationary ball or a blue object in the background. Move the ball and check the marker follows it. A missing player feed can make team scoring less reliable.

If **Start camera** stalls, check the message above the preview. On Android, open the saved page in Chrome. Check **Chrome → Settings → Site settings → Camera** and **Android Settings → Apps → Chrome → Permissions → Camera**. Only camera access is needed. After an access timeout, tap **Reload camera page** and then **Start camera** to clear the pending request. A paired browser can report the outcome even before video starts. The laptop saves just the time and a status code in `camera-start.jsonl` alongside `timing.jsonl`.

The initial page and pairing use HTTPS. Tracking uses binary messages on persistent connections. New positions can supersede a lost datagram. Hits, resets and clock synchronization use a reliable secure WebSocket. A separate WebSocket carries JPEG previews, with a lower frame rate under load. A missing datagram acknowledgment automatically returns the sender to WebSocket. Phones without WebTransport use the same fallback. Camera processing still runs on the phones. No native phone installation is required.

Allow TCP and UDP on `PHONE_PORT` (default 4174) for the application on your private subnet only. For port 4174, run the optional [Windows helper](tools/enable-quic.ps1) as administrator with `-TcpRuleName` set to the existing inbound TCP rule name and `-Subnet` set to your private IPv4 /24 network in CIDR notation. It adds a UDP rule only when the app, private profile, port and subnet match. To remove that rule use `Remove-NetFirewallRule -Name Jonglage-QUIC-4174` as administrator. Set `LAN_IP` if the app chooses the wrong adapter. Reserve the laptop's Wi-Fi address if it changes often.

The QR invitation changes on launch. A paired camera uses a host-only secure cookie for up to one year. Browsers that clear cookies on exit can require approval again. Clear this site's browser data to forget the laptop on one phone, or launch Jonglage with `--forget-phones` to invalidate all previous pairings. The optional browser scoreboard uses QR pairing only.

The [office camera layout](docs/camera-layout.html) shows positions for three cameras and an optional fourth. Start with the stands on rigid surfaces clear of the playing area. Aim at waist height and check that every camera can see feet and the top of a high arc. An elevated phone requires a verified support and secondary retention. Keep tabletop stands on the ground or furniture.

### Reading camera timing

After updating the laptop, reload the bookmarked phone page once. Supported phones can send a frame before it reaches the display. The sender uses the earlier copy only when its timestamp can be verified and keeps the normal video callback as a fallback.

Each phone synchronizes to the laptop using timestamps from both ends of several probes. A delayed response has less influence when faster samples are available. Gradual corrections preserve frame order and the original capture time stays attached to delayed player scans, hits and previews. When processing slows down, the phone reduces preview and obstruction-check work first.

When copying camera pixels stays slow, the phone can request a smaller image from the same camera while the ball is idle. The ball detector still searches the full frame at a maximum edge of 480 pixels. The laptop's `timing.jsonl` reports the incoming resolution, detector engine and separate estimates for pixel copying and computation when available.

- **Frame age** is the smoothed time from capture to the Rust referee. At 30 fps, 60 ms is about two frame intervals. Some devices only report from the video callback, which misses earlier camera buffering. The laptop starts timing when FFmpeg delivers an image. The **95th percentile** shows the slower end of recent frame ages over five seconds.
- **On phone** samples the time before sending, including the ball detector. **Estimated transit** uses the same packet and ends at the laptop relay. Clock synchronization limits its accuracy. A negative estimate appears as a dash. **Rust queue** covers relay arrival or local detector completion through handoff to the referee. The different sampling intervals mean the numbers need not add up exactly.
- **Control RTT** measures a complete WebSocket Ping/Pong round trip, even if tracking uses QUIC. Player scans and JPEG previews run separately from the ball updates.
- Rust processes observations independently of window redraws. The referee allows 340 ms from a possible contact to combine views and check the trajectory. In Team mode this can extend to 455 ms for a delayed player scan. This window overlaps frame delivery.

## Optional browser scoreboard

For the original scoring engine run `cargo run --release --locked -- --web`, then open [the scoreboard](http://localhost:4173/). Close the native app first. The browser scoreboard listens on loopback only. Its last 500 decision summaries are saved under `jonglage.decisions.v1` in site storage. Both modes use the same phone connections. The following sections describe the browser controls.

## Play

- Enable a camera and keep the players, ball and floor in view. Toss the ball or lift it with a foot to begin.
- **Team** counts a touch when the player changes. **Solo** counts each legal touch.
- Floor and hand calls save the score and reset the round. Use **Undo** to correct a mistaken call. A late roll-in can reset silently. Automatic floor sounds have a 5-second cooldown, extended to 15 seconds for rounds without a point.
- After three seconds without confirmed ball motion in any camera, Jonglage saves the round silently. A countdown appears during the last two seconds. Frozen blue patches and single-frame sightings do not keep a round alive. The timer pauses if every camera stops sending frames. A manual start or an undo needs fresh ball motion before the timer can start again.
- **Reset round** saves the full score immediately. **Undo reset** restores it until the next round starts. A ball held after an incoming pass can trigger a hand call. A pickup after a longer interruption can end play quietly.
- Scores use the recorded German voice. Open **Sounds** to test a score, choose a speaker and select a hand call and a groin reaction. **Random** chooses a new reaction for each groin hit. **Compare** previews all four without changing the selection. The browser remembers mute, speaker and reactions for this site. If the speaker disconnects, the browser uses the system default until it reconnects.

| Key | Action |
| --- | --- |
| M | Toggle game audio |
| + / − | Correct the score |
| F / H | Call a drop or hand touch |
| R | Save and reset the current round |
| Space | Pause, resume, finish or save, as shown on the scoreboard |

## Add phones

Select **Add phone camera** and follow the pairing instructions above. A phone paired to the native app can reuse its bookmark with the browser scoreboard.

If the phone cannot connect, check that the network allows devices to communicate and that the laptop allows incoming TCP traffic on port 4174 from the office network. Set `LAN_IP` before starting if the app chooses the wrong network adapter.

After starting each phone, tap **Dim & lock controls** to darken the page and block accidental taps. Tap **Unlock controls** and then confirm within three seconds. Keep the camera page in the foreground. This mode leaves the phone itself unlocked. The app asks the browser to prevent automatic sleep, but the phone can decline or release that request. Pressing the power button or leaving the page pauses the feed.

## 3D view and camera placement

Open **3D view & replay**. With at least two cameras, **Combined** opens by default. Keep the cameras still and play where their views overlap. Jonglage uses matching ball movements and visible players to learn camera positions automatically. The alignment badge shows how many views share a coordinate system. If it stalls, move the ball across the area where both cameras can see it. Scoring can still use each camera's independent observations while alignment is pending.

Drag to orbit. Choose **Top** to see where each aligned camera sits and which way it faces. **Room** switches between the office and a plain grid. The office uses the measured floor plan in [office-dashboards-3d](https://github.com/codeunity/office-dashboards-3d/blob/e17ee6dfa0e71432053bb9f3d076cc0b8b328499/src/office-plan.js) and the [furniture positions](https://github.com/codeunity/office-dashboards-3d/blob/e17ee6dfa0e71432053bb9f3d076cc0b8b328499/src/office-furniture.js). The camera offset and decorative details come from the recordings. The layout assumes the laptop is on the usual desk facing the clock wall. It stays fixed if the laptop moves. Phone views use the grid until aligned with the laptop.

The viewer samples small patches on the torso, arms, legs and feet to estimate clothing colors and sleeve and trouser lengths. Shoulder and hip spans and standing leg proportions help size the figures. Faces stay blank. Lighting, cropping and overlapping players can mislead these estimates. Each player gets a shared number, and a blue ring indicates sightings from multiple cameras. Faded figures show estimated positions during short gaps. A long occlusion, two similar players crossing, or moving the reference camera can change a number. Only reliable associations at a measured contact can affect team scoring. Estimated poses never create points.

The scoreboard keeps running while you pause and step between decisions. Each camera and the combined room keep 30 seconds of positions in memory. Switching angles preserves the selected moment. Live motion follows each player independently. Replays use the capture times of individual poses and ball sightings to animate between observations, including when a camera repeats a frame.

The live 3D view buffers an additional 95–210 ms beyond estimated delivery time so the ball and slower pose results can be drawn at the same instant. Video and scoring run independently. Use **Top** when a kick looks right from the front but the ball appears to turn in midair.

### Automatic ball calibration

Leave the cameras still and play normally. A few passes in different directions and at different heights help more than repeated bounces in one place. Each phone learns its position relative to the reference camera independently. Look below the 3D view to see which phones have calibrated, how many paired sightings they used and the estimated timing adjustment in milliseconds. **Triangulated** marks a ball position supported by intersecting camera rays. A phone can still contribute via floor alignment while it learns.

The recording header shows how many cameras share the room map. **Floor only** means the phone can help place players while Jonglage learns the camera geometry needed to estimate the ball's depth. In review, a late phone observation can refine the position at its original capture time. This does not move the live ball backwards or change a score.

The laptop uses a background worker to compare the ball's vertical motion across cameras and check for a residual timing offset of up to 300 ms. It pairs measured image coordinates, estimates the phone's 3D position, yaw, pitch, roll and relative focal length, then checks the result against sightings excluded from the fit. The solver needs at least 24 pairs spread over 2.1 seconds and two consistent solutions with fresh observations. Frozen frames, small movements in one direction, occlusions and nearly parallel views can prevent a reliable solution. A rotation resets the camera. Persistent disagreement discards a stale solution and starts learning again.

This follows the idea of using the ball as a moving calibration target in [Miyata et al.](https://openaccess.thecvf.com/content_cvpr_2017_workshops/w2/papers/Miyata_Ball_3D_Trajectory_CVPR_2017_paper.pdf). Jonglage estimates scale from the ball's apparent radius and assumes a centred lens with an approximate reference field of view. Lens distortion and absolute scale remain uncertain. The timing adjustment applies to matching ball observations only. It never rewrites the clocks used by the referee. The worker receives numeric observations and keeps no images.

### Reading a reconstruction

Open **3D view & replay → Tracking quality** to check measured, estimated and missing ball positions, the average number of active players and the point, repeat and unclear calls. The live figures cover the recent buffer. Saved views use the whole replay. [Compare two builds on the same log](docs/tracking.md) for a timing-based touch check, player stability and ball motion measurements.

A dashed ring marks an estimated ball. The live view can follow a short gap for up to 180 ms using recent measured motion. Replay can also fit a short arc through a gap of up to 330 ms when the approach and departure agree. A phone with uncertain depth can supply a direction when the ball is hidden from the laptop. Display estimates never award points, reset a rally or train camera alignment. When players overlap, a faded figure can stay visible for up to 3.5 seconds while the nearer player blocks the view.

Click **Stop** to download one ZIP containing the silent video and its matching tracking log. Recording also stops and downloads automatically after **15 minutes**. Wait for the download before closing the tab. Uncheck **Save video and tracking log together in a ZIP** for video only. The tab keeps a 3D replay per angle and a backup of the last included log until you record again or reload.

Keep the ZIP private. The JSON Lines log includes ball observations, player poses, clothing colors, estimated proportions, camera timings and alignment, scoring decisions and final round scores. [How to replay the log](docs/tracking.md).

Place the laptop far enough back to leave visible floor under the closest player's shoes and space above high arcs. Place a phone roughly a quarter turn around the group, looking across the playing area. A diagonal view can separate players who overlap in front of the laptop. Both screens give guidance for cropping, sideways views and obstructions. Start with a clear view of several standing players. **Player data delayed** means video frames are arriving but fresh player scans have stopped. The phone reduces work after repeated slow scans and retries a stalled worker once. If **Players unavailable** persists, restart that phone's camera.

The 3D view uses estimated joint depth relative to the hips, apparent torso size, shoe positions and ball radius. It assumes a 51 cm torso and a ball radius of 8.2 cm for display. The laptop estimates rotation, scale and translation on the floor plane for each additional camera. It aligns observations by capture time, rejects inconsistent matches and rechecks the fit during play. Changing a phone's orientation restarts alignment for that view. Pale limbs include inferred or recently lost positions. The ball trail breaks at gaps. The reconstruction cannot establish exact distances or prove a contact.

**Depth adjusted** means the renderer found a likely contact and a compatible limb close to the camera's line of sight. It corrects the ball's estimated distance along that direction and gradually blends the change into the surrounding flight. Ambiguous players and stale landmarks can veto a correction. The renderer fits short segments of free flight separately around impacts, an approach informed by [research on soccer ball trajectories](https://strathprints.strath.ac.uk/29273/).

[MediaPipe's 3D landmarks](https://developers.google.com/edge/mediapipe/solutions/vision/pose_landmarker?tab=Web) use the hips as their origin. Player positions in the room remain approximate even when the ball is triangulated. Save the tracking log alongside video to preserve per-camera timestamps when investigating timing errors.

Ball confidence is current. The other bars show independent evidence for the displayed decision. Reviewing calls with **Yes** and **No** saves feedback locally. After five reviews of a category, the panel estimates its chance of being correct with add-one smoothing, `(right + 1) / (reviews + 2)`. This depends on which calls you reviewed and cannot measure missed touches.

An optional `recordings/latest.json` holds a locally reconstructed session. [Open replay](http://localhost:4173/#replay) loads this file without starting cameras. From a live view, choose **Open saved replays…** in the camera menu to load it on demand. Only the laptop can fetch it. It is ignored by Git. The app expects a name, foot and ball coverage percentages, time-ordered frames from `Room.step` and decision events from `Referee.onDetection`, with times in milliseconds. Optional individual views in `angles` and the shared `combined` view use the same event list and time axis. Each has a name and a list of frames. The optional `archive` array holds older sessions in the same format, each with its own timeline.

Use the recording buttons to switch sessions, then select an individual camera to inspect an angle. A link such as [#replay/1/59.167](http://localhost:4173/#replay/1/59.167) selects the first recording and seeks to 59.167 seconds. Session numbers follow the current file order, starting at 1. The combined view opens when available.

Recorded players can include an `appearance` object. To keep an older replay compact, each view can instead store `outfits` keyed by its player numbers. Each value holds one profile or a time-ordered list of profiles with `from` in milliseconds. Phone angles can supply a fixed `roomPose` with `x` and `z` in laptop metres, `yaw` in radians and the floor alignment `scale`. These display hints are optional.

## Processing and development

The Rust host handles local files, TLS, pairing and phone relays. Each browser runs the Rust WebAssembly ball detector on its own CPU, with a JavaScript fallback. The largest edge is 480 pixels. MediaPipe pose and obstruction models use the CPU. Wide laptop frames on devices with at least six logical processors use two overlapping pose scans in parallel. When scans take over 50 ms, laptops reporting at least 12 logical processors and 8 GB of memory can process a second frame concurrently. Busy workers skip frames and discard late results.

Phones use one pose scan per capture. In portrait mode the scan follows the visible players to keep distant limbs large enough to detect and regularly checks the full frame for new players. Ball detection still covers the full image. Phone tracking carries capture times independently of preview decoding.

The laptop browser scores touches and renders the 3D view with Canvas 2D only while open. Hardware acceleration depends on the browser. The app does not force a particular GPU. Live timing shows camera frame rate, smoothed ball processing time including pixel capture, pose throughput and latency, and age of the latest tracking frame.

Run `cargo test --locked` for the host and `npm test` for browser logic tests on Node 22 or later. A prebuilt detector is included. To rebuild it on Windows, run

```powershell
rustup target add wasm32-unknown-unknown
cargo build --manifest-path tracker/Cargo.toml --release --locked --target wasm32-unknown-unknown
Copy-Item -LiteralPath tracker/target/wasm32-unknown-unknown/release/tracker.wasm -Destination public/tracker.wasm
```

## Local learning and review

MediaPipe runs a **pretrained pose network** on each camera. It estimates body landmarks for the current players. The ball detector uses colour, shape and motion. The Rust referee combines these observations across cameras. Tracking a shirt or adjusting to the light during play leaves the pretrained weights unchanged. Playing on one laptop teaches no other laptop.

### Teach your laptop

**Play a Team round. When it ends, click Check score below the game.** If the score is right, click **Yes, that's right**. Otherwise use **−** or **+** and click **Save correction**. You're done. You can skip any round or edit your last answer. This works without Python, video or image samples.

Jonglage compares your total with four variations of the pass rules on the same contacts. Each check updates the comparison on this laptop. After at least five other checks, the saved result may show a second opinion if one setting has reduced total error and improved at least three rounds. The official score and live referee stay unchanged. A total alone cannot identify which contact went wrong or approve a neural model.

The check is available for the latest completed Team round scored by the standard referee during this run. Manually edited, restored or mixed-mode rounds are excluded. Your answers and the counts for each rule stay in `learning/quick.json` in the local app folder.

### Optional video review

For video review or advanced training, run this once in PowerShell from the checkout. Run it again if you installed the older tools without Qt. The installer downloads Python and binary dependencies to a separate environment under your local app data. It leaves the calibration environment alone.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\learning\install.ps1
$python = "$env:LOCALAPPDATA\Jonglage\learning-env\Scripts\python.exe"
```

Open **Teaching → Review a clip**. Jonglage picks a short section of a saved Team video, up to 20 seconds. Choose **Change video** for another recording. Click **Play**, then follow the question on the right.

- **How many points?** Click **+** with each point or enter the total. Skip the lift and repeats. Save once the clip ends.
- **Who kicked the ball?** Click a player at each kick. Jonglage handles repeats. Mark the opening **Lift** and use **Floor** or **Hand** when a round ends. Choose **Enter just the score** if you prefer counting or the view is unclear.

Save and click **Done**. Guided review assigns practice examples automatically. Clips from one run of the app stay together. The same timed clip can appear again after six hours to check your timing. Earlier labels, saved calls and sessions reserved for testing stay hidden.

<details>
<summary>Advanced tools for detailed review, experiments and testing a live model</summary>

Open **Teaching → Advanced tools**. The steps below are optional. Reserve separate sessions before opening their clips for guided practice.

The optional **Teaching** tools use Qt for the guided interface, OpenCV for video decoding and scikit-learn for offline CPU training. They compare the standard Team rules with adjusted pass thresholds, logistic regression, gradient-boosted decision trees and a small neural network. The network sees short ball trajectories and evidence of a player change. The selected model can change a pass decision after the first counted touch. Solo play, opening touches, hand and floor calls remain under rule control. Training these models runs only when requested, in a separate process.

1. Start **Jonglage.cmd**. For timed scoring examples, use **Team**, keep the laptop camera on and make a short manual **Video only** recording with everyone's consent. Start before play, avoid manual score changes and stop after the round. Tracking-only auto-save still contains no images or audio.
2. In **Expert review**, choose **Team ZIP / scoring** and give the physical session an anonymous ID such as `practice1`. Reuse it for every file and burst from the same play session. Choose **Train** here to mark the session as practice data. The separate **Train** button in Advanced tools fits models later. Review samples random time windows, masks the scoreboard and mutes playback. Use **Space** to play or pause, **A/D** to step, **1–9** to choose a player, **K** for a contact and **R** for a repeat. **L** marks the stationary lift. The lift scores zero. The first legal contact after it counts even for the same player.
3. Use **H/F** for hand or floor, **E** to split or join rounds, **?** for uncertainty, **T** for a known total and **U** to undo. Press **V** once per window only when all contacts are visible in a fresh laptop tile. **Enter** confirms each window, including a reviewed zero. Press **S** and check the number of timed windows. Choose **Seal this review** to save, then **Finish** to keep the session blind. Revealing saved calls makes further corrections guided training examples.
4. Later, review the same recording as **pass 2** without seeing the first labels. **Pilot** requires 20 paired scoring contacts, at least 90% agreement within 125 ms and a 95th-percentile difference under 100 ms. This measures your repeatability. It cannot establish independent ground truth. New ZIPs include a laptop timestamp for each video frame. Stale or missing timing, phone-only views and older videos can supply totals. A plain tracking log accepts a known total for a selected interval.
5. Reserve separate physical sessions for **Validation** and **Test**. Their first reviews are frozen. **Train** compares candidates on validation and checks that Rust reproduces Python predictions. It shows missed and extra points, round errors, decision delay and candidate recall. A classifier cannot recover an event the referee never considered. Reserve at least two fresh timed test sessions before training a candidate for live use.
6. In **Models**, choose a model number and **S** for shadow comparison. Restart Jonglage and play normally with tracking storage enabled. Shadow logs the prediction alongside the live rules without affecting the score. **E** checks agreement and consumes the reserved final sessions once. **A** activates an eligible model after restart. **R** restores standard rules. You can also reselect a previously approved model.

**Example for two points.** Pause at each event and press the keys on that frame. Player 1 lifts the ball (`1 L`), kicks it (`1 K`) and kicks it again (`1 R`). Player 2 kicks it (`2 K`), then the ball hits the floor (`F`). Only the first kick by each player scores in this example.

Only complete, reproducible Team recordings qualify for scoring comparisons. Replay must match the live call order, timing, scores and camera votes. A candidate needs a validation gain, 100 matching live shadow comparisons with four fresh cameras, and p95 scoring overhead at most 1 ms. The final session-level 95% interval must support at least 10% fewer misses, with no increase in extra points, reset errors or aggregate count error, no loss of exact rounds and at most 1 ms additional p95 decision delay. Two test sessions are a minimum. A small or inconsistent sample can still leave activation disabled. Results describe the reviewed setup.

### Teach the ball detector and run experiments

**Teaching → Advanced tools → Allow image samples** is off by default. With everyone's permission it saves up to 16 randomly timed and 16 difficult bursts of 15 laptop detector frames each, including empty scenes. Each PNG shows the full laptop view. Sampling stops after 15 minutes or when the laptop camera closes. The 128-burst limit stops collection until you remove samples. It captures no phone pictures or audio. In **Expert review**, drag from the ball centre to its edge or press **N** for a frame with no visible ball. Leave ambiguous frames unmarked.

These offline studies report measurements only. They leave live scoring, camera settings and replay unchanged. Use the same PowerShell variable as above.

For older browser captures, run `& $python .\learning\manage.py footage "D:\My clips"` with your own folder. This adds a local shortcut to both review tools. Run `footage` without a folder to remove it. WebM review uses the video's own timestamps for navigation. Expert review also accepts a total with **T**. When the matching tracking log is present, **totals** compares the recorded browser count separately. These recordings lack the per-tile timing needed for event-level scoring.

| Run with `& $python .\learning\manage.py` | What it checks |
| --- | --- |
| `vision` | Compare native detection, a locally estimated ball hue, a patch verifier and a three-frame neural detector. Reports accuracy and CPU time against a 5 ms target. Requires Rust. Run the installer with `-Vision` to include EfficientDet and compare Pose Landmarker Lite and Full on the same laptop frames. |
| `replay` | Mask raw sightings before fitting. Compare straight-line and ballistic interpolation with a temporal network, including contacts and withheld camera projections when calibrated. Hidden detector sightings measure consistency. Real gaps have no known answer. |
| `contacts` | Compare player association with and without shirt information and check hand and floor classification against reviewed events. |
| `proposals` | When training candidate recall falls below 95%, compare additional reversal proposals and a short-sequence neural model on validation data. |
| `timing PATH` | Check tile staleness in a sealed training ZIP. Only add `--audio` with permission to compare impact peaks from a previously recorded mic track. No speech recognition or automatic labels. |
| `totals` | Compare pass thresholds against known counts. A missed point and an extra point can cancel, so totals alone cannot authorize a model. |
| `diagnose PATH` | Check a closed tracking log or ZIP for live replay parity. |
| `demo` | Simulate federated averaging on two synthetic datasets entirely in memory. |

</details>

### Local files and deletion

The teaching vault is `%LOCALAPPDATA%\Jonglage\learning`, or `learning` under `JONGLAGE_HOME`. Keep that home outside the checkout. The vault contains images, review revisions, model data, session assignments and evaluations. A review temporarily extracts the movie, including any existing mic track, under `work` and removes this copy on normal exit. Close the tools before deleting files. **Open samples** opens the burst folder. Remove individual burst folders as needed. To erase all teaching data, close the app and remove the teaching vault. To erase the original recordings too, remove them separately from `recordings`. Keep review revisions together because each seal refers to its predecessor.

The game checks the model, schema, receipt and source files when loading a selection. Missing or changed evidence restores standard rules. Rechecking large recordings can add startup time. The app has no model upload, sharing service or training endpoint. Keep all personal examples, reviews, learned weights and local thresholds private. Other installations receive only published code and generic defaults.

After building the native release, run `& $python -m unittest discover -s learning` for synthetic checks. Before publishing teaching changes, run `& $python .\tools\check-teaching.py origin/master` and review the outgoing diff. The check allows only reviewed source paths and examines intermediate commits and staged files. It runs locally and is not installed as a Git hook.

## Data and assets

Camera analysis runs locally. Phones send tracking data and previews to the laptop. Browser history and preferences stay in that browser. The desktop app saves settings, decision summaries and, by default, tracking logs on the laptop. You can disable tracking storage in **Replay**. Only a manual **Video + mic** recording captures room audio from the selected laptop input. Get everyone’s permission before recording. Automatic tracking, **Video only** and browser recordings use no microphone.

See [audio credits](public/audio/credits.txt), [voice notes](public/audio/voice-notes.txt) and [MediaPipe notices](public/mediapipe/NOTICE.txt). Redistribution rights for some audio excerpts are unverified.
