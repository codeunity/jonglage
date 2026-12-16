# Jonglage

Jonglage counts touches as players juggle a blue ball. The laptop hosts the scoreboard and can combine its camera with phones on the same local network.

## Run locally

Install Node.js 20 or newer. On Windows, double-click **Jonglage.cmd**. The launcher installs dependencies on first use and opens [the scoreboard](http://localhost:4173/).

From a terminal, run

```sh
npm ci
npm start
```

Open [localhost:4173](http://localhost:4173/). To run the tests, use `npm test`.

## Play

- Enable a camera and keep the players, ball and floor in view. Toss the ball or lift it with a foot to begin.
- **Team** counts a touch when the player changes. **Solo** counts each legal touch.
- Floor and hand calls save the score and reset the round. Use **Undo** to correct a mistaken call.
- Open **Sounds** to choose a speaker, counting voice and hand call. Each groin hit plays one of four reactions at random.

| Key | Action |
| --- | --- |
| M | Toggle game audio |
| + / − | Correct the score |
| F / H | Call a drop or hand touch |
| Space | Pause, resume, finish or save, as shown on the scoreboard |

## Add phones

Join the same Wi-Fi and scan **Add phone camera** on the laptop. Each phone uses HTTPS on port 4174. The server generates a self-signed certificate and a new pairing token on startup. If the browser warns about the certificate, check the address against the laptop's pairing dialog. Scan again after restarting the server.

If the phone cannot connect, check that the network allows devices to communicate and that the laptop allows incoming TCP traffic on port 4174 from the office network. Set `LAN_IP` before starting if the app chooses the wrong network adapter.

## Data and assets

Camera analysis runs locally. Phones send tracking data and previews to the laptop. History and preferences stay in the browser. Recording is optional and saves a silent video locally. Get everyone’s permission before recording. Some browsers require microphone permission to list speakers. The app closes the microphone immediately after access is granted.

See [audio credits](public/audio/credits.txt), [voice notes](public/audio/voice-notes.txt) and [MediaPipe notices](public/mediapipe/NOTICE.txt). Redistribution rights for some audio excerpts are unverified.
