# Checking round counts

Run the following from the project folder. Every command reads local files and writes results to standard output. It does not open cameras, play audio, start the phone server or change round history.

```powershell
$folder = Join-Path $env:LOCALAPPDATA 'Jonglage\recordings'
& .\target\release\jonglage.exe --audit $folder
& .\target\release\jonglage.exe --audit 'C:\path\to\take.zip'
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

## Repeatable checks

```powershell
cargo test --locked --release --target-dir target/native -- --include-ignored
npm test
```
