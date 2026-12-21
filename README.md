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

The app opens in a maximized window with the Windows title bar and taskbar visible. The counter is on the left and **Live 3D** is on the right. Use **F11** or the top-right button to switch between fullscreen and a maximized window. **Esc** closes the current dialog or leaves fullscreen. The round clock starts on the first point and excludes pauses. Choose **Cameras** for all previews, laptop input selection and pairing. A thumbnail under the 3D scene opens the detailed timing for that camera.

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

### Teach from one recording

1. **Record a Team game** with everyone’s permission. Choose **Record → Video only → Start recording**, then stop when you’re done. You can also use an existing video.
2. **Open Teaching and click Review** on the suggested recording. The video plays continuously. Tap **+1 point** for the first legal kick after the lift and each pass to another player. **Opening lift** and **Repeat** score zero.
3. **Mark what you see.** **Ball dropped** or **Hand touch** ends the round and resets the count to zero. A body-part mark is optional and leaves the score alone. For a scoring header, for example, click **+1 point** and **Header**. On a smaller screen, **More actions** opens the extra controls.
4. **Click Finish review** once you’ve reached the end and are happy with your marks. Check the totals, then save. Jonglage learns locally from eligible marks and removes the recording from the list.

**Missed something?** Use **Space** to pause or continue, **←** and **→** to jump five seconds, or drag the timeline. Mark an earlier action and the round totals update automatically. **My marks** lets you jump to or remove an entry. **Undo** reverses the last change. A round with unwatched footage is marked **Partial** and its total stays out of training.

**Suggestions** are optional. Orange ticks highlight moments worth checking. Green ticks show your marks. Clicking a suggestion while playing takes you just before that moment. When paused, it takes you directly to the frame. The video stays editable at the end.

**Ball tracking** is optional too. Choose **Locate ball**, then click the centre of the ball in any clear view. Three consistent samples across saved reviews can start a colour estimate. There’s no quota per recording. **Ball hidden** marks a moment when you can’t see the ball.

**Save for later** keeps your place, including the current count. **Resume** continues there. Teaching prioritizes recordings with useful motion and tracking. It hides tracking-only files, duplicates, completed reviews and videos reserved for independent checks. Opening Teaching from Replay gives the selected video priority if it qualifies.

**Just finished playing?** The optional **Check score** button under the game lets you confirm or correct the last Team total without a video. It compares four pass rules locally and leaves the official score unchanged. It’s available for standard-referee rounds without manual edits, restores or mode changes.

<details>
<summary>One-time setup if the guides are missing</summary>

Run the installer from the checkout in PowerShell. It downloads Python and binary dependencies to a separate environment under your local app data. Run it again if you installed the older tools without Qt.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\learning\install.ps1
```

</details>

<details>
<summary>What does the laptop learn?</summary>

The reviewer hides the original score and plays the video silently. Ball movement, tracking gaps, nearby players and recorded calls help suggest moments to check. Suggestions never stop playback or create labels. Only the actions you mark supply training answers. When tracking is available, the laptop pairs each mark with measurements from that moment.

The game stores each round separately along with the reason it ended. A round cut short by the end of the video keeps its count but is excluded from whole-round training. Older browser videos and desktop recordings without a reliable frame clock can still teach an approximate round count from movement. A local gradient-boosted model needs at least four usable complete rounds with different scores. When possible, Jonglage checks the previous estimate against a fresh play session before learning from it.

Answers about individual moments can train small local classifiers once there are contrasting examples. A few consistent clicks on a clearly visible ball can estimate its colour. The reviewer keeps numeric measurements from your clicks. It doesn’t create a photo collection. A separate, optional **Cameras → Laptop photos** tool can save full laptop images with consent.

Recorded sound triggers can suggest moments to check. Only your answers label them. Each special hit model needs at least two confirmed hits and two contrasting contacts with usable ball and body tracking. For example, two face hits and two headers can start the face model. Marks without tracking are saved locally and excluded from these models. The live sound effects stay unchanged.

On newer recordings with reliable laptop timing and exact replay, the app also tries logistic regression, gradient-boosted trees and a small neural network for pass decisions when there are enough positive and negative examples. Corrected totals alone supply no precise touch times. The desktop uses Qt and OpenCV for review and scikit-learn for fitting on the laptop CPU.

The models trained by **Teaching** stay in the local practice folder. They never replace the live referee. The separate research tools can evaluate a candidate for live use with independently reserved recordings. The single guided review is for practice and cannot serve as an independent test.

Only complete, reproducible Team recordings qualify for scoring comparisons. Replay must match the live call order, timing, scores and camera votes. A candidate needs a validation gain, 100 matching live shadow comparisons with four fresh cameras, and p95 scoring overhead at most 1 ms. The final session-level 95% interval must support at least 10% fewer misses, with no increase in extra points, reset errors or aggregate count error, no loss of exact rounds and at most 1 ms additional p95 decision delay. Two test sessions are a minimum. A small or inconsistent sample can still leave activation disabled. Results describe the reviewed setup.

</details>

<details>
<summary>Optional research tools and manual controls</summary>

**Cameras → Laptop photos → Save photos** requires permission from everyone in view. It saves up to 16 randomly timed and 16 difficult bursts of 15 full laptop frames each. No phone pictures or audio are sampled. Sampling stops after 15 minutes or when the laptop camera closes. **Stop photos** ends it sooner. The 128-burst limit stops collection until you remove samples. Use **Mark a photo** to click the centre and edge of the ball. **No ball** labels an empty frame and **Skip** leaves an unclear image unlabelled.

For command-line use, set `$python = "$env:LOCALAPPDATA\Jonglage\learning-env\Scripts\python.exe"` in PowerShell. Run `& $python .\learning\manage.py` with `sessions` for the one-pass reviewer, `review` for manual labels, `pilot` for timing agreement, `train` for an independent study or `models` to manage selections. The separate research protocol uses blind repeat reviews and reserved sessions. None of those steps are part of everyday Teaching.

For older browser captures, run `& $python .\learning\manage.py footage "D:\My clips"` with your own folder. This adds a local shortcut to both review tools. Run `footage` without a folder to remove it. WebM review uses the video's own timestamps for navigation. When the matching tracking log is present, **totals** compares the recorded browser count separately. These recordings lack the per-tile timing needed for event-level scoring.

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

The teaching vault is `%LOCALAPPDATA%\Jonglage\learning`, or `learning` under `JONGLAGE_HOME`. Keep that home outside the checkout. The vault contains images, review revisions, model data, session assignments and evaluations. A review temporarily extracts the movie, including any existing mic track, under `work` and removes this copy on normal exit. Close the tools before deleting files. **Open photos** opens the burst folder. Remove individual burst folders as needed. To erase all teaching data, close the app and remove the teaching vault. To erase the original recordings too, remove them separately from `recordings`. Keep review revisions together because each seal refers to its predecessor.

The game checks the model, schema, receipt and source files when loading a selection. Missing or changed evidence restores standard rules. Rechecking large recordings can add startup time. The app has no model upload, sharing service or training endpoint. Keep all personal examples, reviews, learned weights and local thresholds private. Other installations receive only published code and generic defaults.

After building the native release, run `& $python -m unittest discover -s learning` for synthetic checks. Before publishing teaching changes, run `& $python .\tools\check-teaching.py origin/master` and review the outgoing diff. The check allows only reviewed source paths and examines intermediate commits and staged files. It runs locally and is not installed as a Git hook.

## Data and assets

Camera analysis runs locally. Phones send tracking data and previews to the laptop. Browser history and preferences stay in that browser. The desktop app saves settings, decision summaries and, by default, tracking logs on the laptop. You can disable tracking storage in **Replay**. Only a manual **Video + mic** recording captures room audio from the selected laptop input. Get everyone’s permission before recording. Automatic tracking, **Video only** and browser recordings use no microphone.

See [audio credits](public/audio/credits.txt), [voice notes](public/audio/voice-notes.txt) and [MediaPipe notices](public/mediapipe/NOTICE.txt). Redistribution rights for some audio excerpts are unverified.
