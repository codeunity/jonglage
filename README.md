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
- Scores use the recorded German voice. Open **Sounds** to test a score, choose a speaker or select a hand call. Each groin hit plays one of four reactions at random.

| Key | Action |
| --- | --- |
| M | Toggle game audio |
| + / − | Correct the score |
| F / H | Call a drop or hand touch |
| Space | Pause, resume, finish or save, as shown on the scoreboard |

## Add phones

Join the same Wi-Fi and scan **Add phone camera** on the laptop. Each phone uses HTTPS on port 4174. The server generates a self-signed certificate and a new pairing token on startup. If the browser warns about the certificate, check the address against the laptop's pairing dialog. Scan again after restarting the server.

If the phone cannot connect, check that the network allows devices to communicate and that the laptop allows incoming TCP traffic on port 4174 from the office network. Set `LAN_IP` before starting if the app chooses the wrong network adapter.

After starting each phone, tap **Dim & lock controls** to darken the page and block accidental taps. Tap **Unlock controls** and then confirm within three seconds. Keep the camera page in the foreground. This mode leaves the phone itself unlocked. The app asks the browser to prevent automatic sleep, but the phone can decline or release that request. Pressing the power button or leaving the page pauses the feed.

## 3D view and camera placement

Open **3D view & replay**. With at least two cameras, **Combined** opens by default. Keep the cameras still and play where their views overlap. Jonglage uses matching ball movements and visible players to learn camera positions automatically. The alignment badge shows how many views share a coordinate system. If it stalls, move the ball across the area where both cameras can see it. Scoring can still use each camera's independent observations while alignment is pending.

Drag to orbit or choose **Top** to see where each aligned camera sits and which way it faces. The laptop normally defines the room origin. Each player gets a shared number, and a blue ring indicates sightings from multiple cameras. Faded figures show estimated positions during short gaps. A long occlusion, two similar players crossing, or moving the reference camera can change a number. Only reliable associations at a measured contact can affect team scoring. Estimated poses never create points.

The scoreboard keeps running while you pause and step between decisions. Each camera and the combined room keep 30 seconds of positions in memory. Switching angles preserves the selected moment. Live smoothing affects only the display.

Recording a video also keeps a separate 3D replay per angle and a tracking log in this tab until the next recording or reload. The video downloads automatically. To save the log, reopen **Record** and choose **Save tracking log**. The optional JSON Lines file includes player poses, shirt color samples, ball observations, scoring decisions and score changes. Treat it as private. Subtract the first row's `at` from timestamps for milliseconds since recording started. Camera rows identify the view and its dimensions. Input rows carry the original capture `time` and laptop processing time `at`.

Place the laptop far enough back to leave visible floor under the closest player's shoes and space above high arcs. Place a phone roughly a quarter turn around the group, looking across the playing area. A diagonal view can separate players who overlap in front of the laptop. Both screens give guidance for cropping, sideways views and obstructions. Start with a clear view of several standing players.

The 3D view uses estimated joint depth relative to the hips, apparent torso size, shoe positions and ball radius. It assumes a 51 cm torso and a ball radius of 8.2 cm for display. The laptop estimates rotation, scale and translation on the floor plane for each additional camera. It aligns observations by capture time, rejects inconsistent matches and rechecks the fit during play. Changing a phone's orientation restarts alignment for that view. Pale limbs include inferred or recently lost positions. The ball trail breaks at gaps. The reconstruction cannot establish exact distances or prove a contact.

Ball confidence is current. The other bars show independent evidence for the displayed decision. Reviewing calls with **Yes** and **No** saves feedback locally. After five reviews of a category, the panel estimates its chance of being correct with add-one smoothing, `(right + 1) / (reviews + 2)`. This depends on which calls you reviewed and cannot measure missed touches.

An optional `recordings/latest.json` holds a locally reconstructed session. [Open replay](http://localhost:4173/#replay) loads this file without starting cameras. Only the laptop can fetch it. It is ignored by Git. The app expects a name, foot and ball coverage percentages, time-ordered frames from `Room.step` and decision events from `Referee.onDetection`, with times in milliseconds. Optional individual views in `angles` and the shared `combined` view use the same event list and time axis. Each has a name and a list of frames.

## Processing and development

The Rust host handles local files, TLS, pairing and phone relays. Each browser runs the Rust WebAssembly ball detector on its own CPU, with a JavaScript fallback. The largest edge is 480 pixels. MediaPipe pose and obstruction models use the CPU. Wide laptop frames on devices with at least six logical processors use two overlapping pose scans in parallel. Phones use one pose scan. Workers skip busy frames. Phone tracking carries capture times alongside previews, independently of preview decoding.

The laptop browser scores touches and renders the 3D view with Canvas 2D only while open. Hardware acceleration depends on the browser. The app does not force a particular GPU. Live timing shows camera frame rate, smoothed ball processing time including pixel capture, pose throughput and latency, and age of the latest tracking frame.

Run `cargo test --locked` for the host and `node --test` for optional browser logic tests on Node 22 or later. A prebuilt detector is included. To rebuild it on Windows, run

```powershell
rustup target add wasm32-unknown-unknown
cargo build --manifest-path tracker/Cargo.toml --release --locked --target wasm32-unknown-unknown
Copy-Item -LiteralPath tracker/target/wasm32-unknown-unknown/release/tracker.wasm -Destination public/tracker.wasm
```

## Data and assets

Camera analysis runs locally. Phones send tracking data and previews to the laptop. History and preferences stay in the browser. Recording is optional and saves a silent video locally. Get everyone’s permission before recording. Some browsers require microphone permission to list speakers. The app closes the microphone immediately after access is granted.

See [audio credits](public/audio/credits.txt), [voice notes](public/audio/voice-notes.txt) and [MediaPipe notices](public/mediapipe/NOTICE.txt). Redistribution rights for some audio excerpts are unverified.
