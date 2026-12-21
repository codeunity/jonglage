//! Optional <file stem>.labels.json, created independently from the raw
//! recording. All times are milliseconds from this file's start, end exclusive.
//! {"version":1,"windows":[{"split":"holdout","fromMs":0,"toMs":8000,
//! "score":2,"touchesMs":[1000,2500]}]}
//! Omit touchesMs for totals spoken aloud. They establish no contact times.
use super::{Path, Result, Trail, Value, json, report::matched};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Labels {
    version: u32,
    windows: Vec<Window>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Split {
    Tune,
    Holdout,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Window {
    split: Split,
    from_ms: f64,
    to_ms: f64,
    score: usize,
    touches_ms: Option<Vec<f64>>,
}

impl Labels {
    pub fn read(path: &Path) -> Result<Option<Self>> {
        let file = path.with_extension("labels.json");
        if !file.try_exists()? {
            return Ok(None);
        }
        if file.metadata()?.len() > 8 * 1024 * 1024 {
            return Err("Oversized audit labels".into());
        }
        Ok(Some(serde_json::from_slice(&std::fs::read(file)?)?))
    }

    pub fn absolute(mut self, start: f64, end: f64) -> Result<Vec<Window>> {
        if self.version != 1 {
            return Err("Unsupported audit labels".into());
        }
        self.windows.sort_by(|x, y| x.from_ms.total_cmp(&y.from_ms));
        let mut last = 0.;
        for w in &mut self.windows {
            let range = w.from_ms..w.to_ms;
            if w.from_ms < last
                || range.is_empty()
                || w.to_ms > end - start + 1.
                || w.score > 100_000
            {
                return Err("Invalid, overlapping or out-of-range label window".into());
            }
            if let Some(times) = &mut w.touches_ms {
                if times.len() != w.score
                    || times.iter().any(|t| !range.contains(t))
                    || times.windows(2).any(|p| p[1] <= p[0])
                {
                    return Err("Expected one increasing timestamp per annotated touch".into());
                }
                for t in times {
                    *t += start;
                }
            }
            last = w.to_ms;
            w.from_ms += start;
            w.to_ms += start;
        }
        Ok(self.windows)
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Metrics {
    windows: usize,
    exact: usize,
    short_by: usize,
    over_by: usize,
    timed_windows: usize,
    missed_touches: usize,
    false_counts: usize,
}

impl Metrics {
    fn add(&mut self, window: &Window, events: &[f64]) {
        let counts = &events[events.partition_point(|t| *t < window.from_ms)
            ..events.partition_point(|t| *t < window.to_ms)];
        self.windows += 1;
        self.exact += usize::from(window.score == counts.len());
        self.short_by += window.score.saturating_sub(counts.len());
        self.over_by += counts.len().saturating_sub(window.score);
        if let Some(truth) = &window.touches_ms {
            let pairs = matched(counts, truth);
            self.timed_windows += 1;
            self.missed_touches += truth.len() - pairs;
            self.false_counts += counts.len() - pairs;
        }
    }
}

pub(super) fn evaluate(labels: &[Window], a: &Trail, b: &Trail) -> Result<Value> {
    if labels.is_empty() {
        return Ok(Value::Null);
    }
    if labels.windows(2).any(|w| w[0].to_ms > w[1].from_ms) {
        return Err("Overlapping label windows across files".into());
    }
    for r in a.rounds.iter().chain(&b.rounds) {
        let i = labels.partition_point(|l| l.to_ms <= r.first);
        let mut overlapping = labels[i..].iter().take_while(|l| l.from_ms <= r.last);
        if let Some(first) = overlapping.next()
            && overlapping.any(|l| l.split != first.split)
        {
            return Err("One rally cannot cross tune and holdout sets".into());
        }
    }
    let old: Vec<_> = a.counts().collect();
    let new: Vec<_> = b.counts().collect();
    let metrics = |split| {
        let (mut recorded, mut replayed) = (Metrics::default(), Metrics::default());
        for window in labels.iter().filter(|l| l.split == split) {
            recorded.add(window, &old);
            replayed.add(window, &new);
        }
        json!({"recorded":recorded,"replayed":replayed})
    };
    Ok(json!({"tune":metrics(Split::Tune),"holdout":metrics(Split::Holdout)}))
}
