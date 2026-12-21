//! A second opinion for completed Team rounds. A player supplies one total,
//! never contact times. These examples cannot approve or change a live model.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
};

/// (Player-change margin, flight width) in the same order as the saved counts.
pub const VARIANTS: [(f64, f64); 4] = [(-0.5, 9.), (0.5, 9.), (0., 7.), (0., 11.)];
const FILE: &str = "quick.json";

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub id: u64,
    pub score: u32,
    pub alternatives: [u32; VARIANTS.len()],
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Example {
    round: Round,
    actual: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    version: u8,
    variants: [(f64, f64); VARIANTS.len()],
    examples: Vec<Example>,
}

#[derive(Default)]
pub struct Feedback {
    examples: BTreeMap<u64, Example>,
    // Avoid re-scanning the full history on every paint.
    gain: [i64; VARIANTS.len()],
    wins: [usize; VARIANTS.len()],
}

impl Example {
    fn gain(self, i: usize) -> i64 {
        i64::from(self.round.score.abs_diff(self.actual))
            - i64::from(self.round.alternatives[i].abs_diff(self.actual))
    }
}

impl Feedback {
    pub fn len(&self) -> usize {
        self.examples.len()
    }

    pub fn actual(&self, id: u64) -> Option<u32> {
        self.examples.get(&id).map(|e| e.actual)
    }

    /// Minimize absolute count error over *other* rounds. Require repeated
    /// improvement and abstain if equally good alternatives disagree.
    pub fn estimate(&self, round: Round) -> Option<u32> {
        let current = self.examples.get(&round.id);
        if self.len() - usize::from(current.is_some()) < 5 {
            return None;
        }
        let mut best = 0;
        let mut suggestion = None;
        for (i, candidate) in round.alternatives.into_iter().enumerate() {
            let excluded = current.map_or(0, |e| e.gain(i));
            let gain = self.gain[i] - excluded;
            if gain > best {
                best = gain;
                let wins = self.wins[i] - usize::from(excluded > 0);
                suggestion = (wins >= 3 && candidate != round.score).then_some(candidate);
            } else if gain == best && suggestion != Some(candidate) {
                suggestion = None;
            }
        }
        suggestion
    }

    pub fn load(dir: &Path) -> Result<Self, String> {
        let bytes = match fs::read(dir.join(FILE)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("Could not read saved scores. {e}")),
        };
        let data: Data = serde_json::from_slice(&bytes)
            .map_err(|_| "Saved scores are damaged. The file was left untouched.")?;
        if data.version != 1 || data.variants != VARIANTS {
            return Err("Saved scores use a different set of rules.".into());
        }
        let mut feedback = Self::default();
        for e in data.examples {
            if feedback.examples.insert(e.round.id, e).is_some() {
                return Err("Two saved rounds have the same ID.".into());
            }
        }
        feedback.fit();
        Ok(feedback)
    }

    fn fit(&mut self) {
        self.gain.fill(0);
        self.wins.fill(0);
        for e in self.examples.values() {
            for i in 0..VARIANTS.len() {
                let gain = e.gain(i);
                self.gain[i] += gain;
                self.wins[i] += usize::from(gain > 0);
            }
        }
    }

    pub fn save(&mut self, dir: &Path, round: Round, actual: u32) -> Result<(), String> {
        self.update(dir, round.id, Some(Example { round, actual }))
    }

    pub fn forget(&mut self, dir: &Path, id: u64) -> Result<(), String> {
        self.update(dir, id, None)
    }

    fn update(&mut self, dir: &Path, id: u64, change: Option<Example>) -> Result<(), String> {
        // A second dashboard may have written since startup. Re-read under
        // a separate lock so the destination can be replaced on Windows.
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("quick.lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock().map_err(|_| "Scores are busy. Try again.")?;
        let mut next = Self::load(dir)?;
        if let Some(example) = change {
            if next
                .examples
                .get(&id)
                .is_some_and(|e| e.round != example.round)
            {
                return Err("This score belongs to a different round.".into());
            }
            next.examples.insert(id, example);
        } else {
            next.examples.remove(&id);
        }
        let data = Data {
            version: 1,
            variants: VARIANTS,
            examples: next.examples.values().copied().collect(),
        };
        data.write(dir)
            .map_err(|e| format!("Could not save your score. {e}"))?;
        next.fit();
        *self = next;
        Ok(())
    }
}

impl Data {
    fn write(&self, dir: &Path) -> io::Result<()> {
        let tmp = dir.join(format!(
            "quick-{:016x}.tmp",
            getrandom::u64().map_err(io::Error::other)?
        ));
        let mut options = fs::File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.write(true).create_new(true).open(&tmp)?;
        let result = (|| {
            file.write_all(&serde_json::to_vec(self)?)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, dir.join(FILE))
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(id: u64) -> Round {
        Round {
            id,
            score: 6,
            alternatives: [8, 5, 6, 6],
        }
    }

    fn scratch() -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("jonglage-score-{:016x}", getrandom::u64().unwrap()));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn edits_are_one_vote_and_estimates_exclude_the_current_round() {
        let dir = scratch();
        let mut feedback = Feedback::load(&dir).unwrap();
        assert_eq!(feedback.len(), 0);
        for id in 1..=5 {
            feedback.save(&dir, round(id), 8).unwrap();
        }
        assert_eq!(feedback.estimate(round(5)), None);
        assert_eq!(feedback.estimate(round(6)), Some(8));
        feedback.save(&dir, round(6), 0).unwrap();
        assert_eq!(feedback.estimate(round(6)), Some(8));
        feedback.save(&dir, round(6), 5).unwrap();
        let mut loaded = Feedback::load(&dir).unwrap();
        assert_eq!(loaded.len(), 6);
        assert_eq!(loaded.actual(6), Some(5));
        loaded.forget(&dir, 1).unwrap();
        loaded.forget(&dir, 1).unwrap();
        let loaded = Feedback::load(&dir).unwrap();
        assert_eq!(loaded.actual(1), None);
        assert_eq!(loaded.estimate(round(6)), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn no_suggestion_for_a_tie_a_lone_outlier_or_the_standard_score() {
        let mut feedback = Feedback::default();
        for id in 1..=6 {
            let actual = if id <= 3 { 6 } else { 8 };
            feedback.examples.insert(
                id,
                Example {
                    round: round(id),
                    actual,
                },
            );
        }
        feedback.fit();
        assert_eq!(feedback.estimate(round(7)), None);
        // Of the six examples, three favour the rules and three favour 8.
        // Excluding a 6 leaves three gains and two losses.
        assert_eq!(feedback.estimate(round(1)), Some(8));
        assert_eq!(feedback.estimate(round(6)), None);
        for e in feedback.examples.values_mut() {
            e.round.alternatives = [6; 4];
        }
        feedback.examples.get_mut(&6).unwrap().round.alternatives[0] = 8;
        feedback.fit();
        assert_eq!(feedback.estimate(round(7)), None);
        for e in feedback.examples.values_mut() {
            e.round.alternatives = [e.actual, e.actual, 6, 6];
        }
        feedback.fit();
        // The two equally good candidates disagree on the current example.
        assert_eq!(feedback.estimate(round(7)), None);
        let mut next = round(7);
        next.alternatives[1] = 8;
        assert_eq!(feedback.estimate(next), Some(8));
        next.alternatives = [6; 4];
        assert_eq!(feedback.estimate(next), None);
    }

    #[test]
    fn stale_view_merges_edits_and_broken_files_are_never_overwritten() {
        let dir = scratch();
        let mut a = Feedback::default();
        let mut b = Feedback::default();
        a.save(&dir, round(1), 0).unwrap();
        b.save(&dir, round(2), 8).unwrap();
        assert_eq!(b.actual(1), Some(0));
        let lock = fs::File::options()
            .write(true)
            .open(dir.join("quick.lock"))
            .unwrap();
        lock.try_lock().unwrap();
        assert!(b.forget(&dir, 1).is_err());
        drop(lock);
        assert_eq!(Feedback::load(&dir).unwrap().actual(1), Some(0));
        let mut collision = round(2);
        collision.score += 1;
        assert!(a.save(&dir, collision, 5).is_err());
        assert_eq!(Feedback::load(&dir).unwrap().actual(2), Some(8));
        let file = dir.join(FILE);
        let bytes = fs::read(&file).unwrap();
        let mut data: Data = serde_json::from_slice(&bytes).unwrap();
        data.examples.push(data.examples[0]);
        data.write(&dir).unwrap();
        assert!(Feedback::load(&dir).is_err());
        data.examples.pop();
        data.variants.swap(0, 1);
        data.write(&dir).unwrap();
        assert!(Feedback::load(&dir).is_err());
        fs::write(&file, b"{").unwrap();
        assert!(b.save(&dir, round(3), 9).is_err());
        assert!(b.forget(&dir, 2).is_err());
        assert_eq!(b.len(), 2);
        assert_eq!(b.actual(2), Some(8));
        assert_eq!(fs::read(&file).unwrap(), b"{");
        fs::remove_dir_all(dir).unwrap();
    }
}
