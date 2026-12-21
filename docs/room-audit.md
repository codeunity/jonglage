# Checking counts and room tracking

Run the following from the project folder. Every command reads local files and writes results to standard output. It does not open cameras, play audio, start the phone server or change round history.

```powershell
$folder = Join-Path $env:LOCALAPPDATA 'Jonglage\recordings'
& .\target\release\jonglage.exe --audit $folder
& .\target\release\jonglage.exe --audit 'C:\path\to\take.zip'
& .\target\release\jonglage.exe --fusion 'C:\path\to\take.zip'
& .\target\release\jonglage.exe --shadow 'C:\path\to\calibrated.tracking.jsonl'
```

## Comparing the existing scorer

`--audit` accepts a native tracking log, a session ZIP or a directory of both. It replays the original observations through the current Rust scorer and applies manual corrections and mode changes. It uses recorded processing times, including the scheduled deadlines between frames. The original host thread can sometimes have processed a different batch at a deadline. See the JSON report for each aligned round, changed decisions, partial rounds, duplicate starts, unreadable files and recorded/replayed totals.

A difference from the saved scoreboard tells you where to inspect the video. It cannot establish who touched the ball. The availability sweep counts camera views with nearby pose and ball data already available at each delay. Two nonempty poses can still show different people.

## Checking against an independent count

Review complete rounds with the scoreboard hidden. Write labels next to the file, replacing its final extension with `.labels.json`. For example, `take.zip` uses `take.labels.json` and `auto-123.tracking.jsonl` uses `auto-123.tracking.labels.json`. Here is a fictional example.

```json
{
  "version": 1,
  "windows": [
    {"split":"tune","fromMs":0,"toMs":5100,"score":2,"touchesMs":[1200,2400]},
    {"split":"holdout","fromMs":6100,"toMs":10200,"score":3}
  ]
}
```

Use non-overlapping intervals in milliseconds from the start of the individual file. The end is exclusive. A spoken total supplies only `score`. Add `touchesMs` when you can see individual impacts. A voice timestamp can lag well behind a kick. Decide whether to include a starting lift before labeling, and follow the same rule across the sample. In Team mode, count consecutive contacts by the same player once.

Keep the holdout rounds separate while tuning. Only timed labels support individual missed-touch and false-count metrics. Compare exact rounds and overall shortfalls and excess counts as well. Check a second physical session before adopting a scoring rule.

## Checking which cameras contributed

`--fusion` opens a native ZIP or tracking file through the desktop replay loader. This includes any matching camera estimates beside the file. The report names the opening view and the room type. It contains aggregate counts and recording-local source numbers only.

- The five entries in `framesByActiveViews` and `ball.bySupportingViews` count frames with zero through four cameras. The ball histogram covers visible samples. Zero means prediction. Missing samples have their own count.
- `playerSamples` counts each displayed player once per frame. `jointUpdates` counts the 17 tracked joints when a body fit updates. It excludes frames where the whole pose is reused.
- `framesBySource` separates ball candidates within 34 ms from samples used for the displayed ball. A camera excluded from ball tracking can still supply player data in an estimated room. Reconnecting can create a new source number.
- `driftFrames` counts frames marked for camera disagreement or a quarantined view. An unaffected camera pair may still produce a valid ball fit. The report measures support. It cannot establish position accuracy.

## Checking the 3D referee

`--shadow` accepts one native ZIP or tracking file containing room calibration. It reports measured, estimated and missing ball frames separately. It looks for changes in the vertical velocity of a measured ball and checks candidate body contacts with independent camera rays near that time. A hand, ceiling or floor candidate is listed separately. It pairs supported candidates with saved points within 160 ms. Unconfirmed candidates and predicted ball positions cannot trigger scoring.

The check detects potential physical contacts. It does not yet assign Team points to players. A valid same-player touch can have no corresponding Team point. Review ambiguous cases against video and spoken totals. Old recordings lack measured camera poses and can run only the ordinary audit.

## Repeatable checks

```powershell
cargo test --locked --release --target-dir target/native -- --include-ignored
npm test
& "$env:LOCALAPPDATA\Jonglage\calibration-env\Scripts\python.exe" -m unittest discover -s calibration
```

The optional Rust tests include a complete simulated calibration and a fifteen-minute simulated room with four cameras. The synthetic timing test excludes phone inference, camera hardware, encoding and drawing. For real-device checks, run all cameras with recording active, then inspect `timing.jsonl` for frame age, pose rate, UI intervals and how often the room relied on estimated ball positions. UI intervals include scheduling delays and do not measure display scanout.
