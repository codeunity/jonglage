//! Validate phone observations before the relay assigns the connection ID.

use serde::{Deserialize, Serialize};

const MAX_SAFE_INT: u64 = (1 << 53) - 1;

pub fn fraction(x: f64) -> bool {
    (0.0..=1.0).contains(&x)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Command {
    Recording { active: bool },
    Reset { id: Option<String> },
    Sample { id: String, x: f64, y: f64 },
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Observation {
    Clock {
        sent_at: f64,
    },
    Sampled {
        ok: bool,
    },
    PoseStatus {
        state: Status,
        #[serde(default)]
        detail: String,
    },
    Frame {
        #[serde(flatten)]
        stamp: Stamp,
        result: Option<Ball>,
        #[serde(skip_serializing_if = "Option::is_none")]
        stats: Option<Stats>,
    },
    Pose {
        #[serde(flatten)]
        stamp: Stamp,
        players: Vec<Player>,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Loading,
    Ready,
    Error,
    Stopped,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stamp {
    width: u16,
    height: u16,
    captured_at: f64,
    epoch: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    wasm: bool,
    frame_ms: f64,
    pose_ms: f64,
    fps: f64,
    pose_fps: f64,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ball {
    x: f64,
    y: f64,
    r: f64,
    confidence: f64,
    hit: bool,
    hit_time: Option<f64>,
}

#[derive(Deserialize, Serialize)]
pub struct Player {
    id: i64,
    shirt: Option<[f64; 3]>,
    landmarks: Vec<Point>,
}

#[derive(Deserialize, Serialize)]
struct Point {
    x: f64,
    y: f64,
    visibility: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    z: Option<f64>,
}

#[derive(Serialize)]
pub struct Report<'a> {
    pub id: &'a str,
    #[serde(flatten)]
    pub observation: Observation,
}

#[derive(Default)]
pub struct Timeline {
    epoch: u64,
    last_frame: Option<f64>,
    last_pose: Option<f64>,
}

impl Timeline {
    // Poses finish asynchronously, so their times advance independently.
    // A resolution/orientation change invalidates both streams at once.
    pub fn accept(&mut self, data: &mut Observation, now: f64) -> Result<bool, ()> {
        let (stamp, pose) = match data {
            Observation::PoseStatus { detail, .. } => {
                if let Some((i, _)) = detail.char_indices().nth(180) {
                    detail.truncate(i);
                }
                return Ok(true);
            }
            Observation::Frame {
                stamp,
                result,
                stats,
            } => {
                if let Some(ball) = result
                    && ![ball.x, ball.y, ball.r, ball.confidence]
                        .into_iter()
                        .all(fraction)
                {
                    return Err(());
                }
                if let Some(s) = stats
                    && ![s.frame_ms, s.pose_ms, s.fps, s.pose_fps]
                        .iter()
                        .all(|n| (0.0..=10_000.0).contains(n))
                {
                    return Err(());
                }
                (stamp, false)
            }
            Observation::Pose { stamp, players } => {
                if players.len() > 6 {
                    return Err(());
                }
                for player in players {
                    if player.id.unsigned_abs() > MAX_SAFE_INT || player.landmarks.len() != 33 {
                        return Err(());
                    }
                    if player
                        .shirt
                        .is_some_and(|rgb| !rgb.iter().all(|v| (0.0..=255.0).contains(v)))
                    {
                        player.shirt = None;
                    }
                    for p in &player.landmarks {
                        if ![p.x, p.y, p.visibility].into_iter().all(fraction)
                            || p.z.is_some_and(|v| !(-3.0..=3.0).contains(&v))
                        {
                            return Err(());
                        }
                    }
                }
                (stamp, true)
            }
            _ => return Ok(true),
        };
        if stamp.epoch > MAX_SAFE_INT
            || ![stamp.width, stamp.height]
                .iter()
                .all(|n| (1..=16_384).contains(n))
        {
            return Err(());
        }
        if stamp.epoch < self.epoch || !(-500.0..=1500.0).contains(&(now - stamp.captured_at)) {
            return Ok(false);
        }
        if stamp.epoch > self.epoch {
            *self = Self {
                epoch: stamp.epoch,
                ..Self::default()
            };
        }
        let latest = if pose {
            &mut self.last_pose
        } else {
            &mut self.last_frame
        };
        if latest.is_some_and(|t| t >= stamp.captured_at) {
            return Ok(false);
        }
        *latest = Some(stamp.captured_at);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn observation(kind: &str, at: u64, epoch: u64) -> Observation {
        serde_json::from_value(json!({"type":kind,"width":640,"height":480,"epoch":epoch,
            "capturedAt":at,"players":[],"result":null}))
        .unwrap()
    }

    #[test]
    fn newer_pose_and_camera_rotation_are_independent() {
        let mut timeline = Timeline::default();
        let mut accept = |kind, at, epoch| {
            timeline
                .accept(&mut observation(kind, at, epoch), 4000.0)
                .unwrap()
        };
        assert!(accept("frame", 3900, 1));
        assert!(!accept("frame", 3900, 1));
        assert!(accept("pose", 3800, 1));
        assert!(!accept("pose", 3700, 1));
        assert!(!accept("frame", 2000, 2));
        assert!(!accept("frame", 5000, 2));
        assert!(accept("frame", 3950, 1));
        assert!(accept("frame", 3800, 2));
        assert!(!accept("pose", 3980, 1));
    }

    #[test]
    fn only_known_fields_and_authenticated_id_survive() {
        let raw = json!({"type":"frame","id":"other","width":640,"height":480,"epoch":1,
            "capturedAt":3900, "extras":true, "result":{"x":0.2,"y":0.4,"r":0.01,
            "confidence":0.97,"hit":false,"nickname":"other"},
            "stats":{"wasm":true,"frameMs":6.2,"poseMs":42,"fps":30,"poseFps":8}});
        let mut observation: Observation = serde_json::from_value(raw).unwrap();
        assert!(
            Timeline::default()
                .accept(&mut observation, 4000.0)
                .unwrap()
        );
        let report = serde_json::to_value(Report {
            id: "mine",
            observation,
        })
        .unwrap();
        assert_eq!(report["id"], "mine");
        assert!(report.get("extras").is_none());
        assert!(report["result"].get("nickname").is_none());
        assert_eq!(report["stats"]["frameMs"], 6.2);
        assert_eq!(report["stats"]["wasm"], true);
    }

    #[test]
    fn accept_optional_pose_depth_and_reject_invalid_geometry() {
        let mut raw = json!({"type":"pose","width":640,"height":480,"epoch":1,"capturedAt":3900,
            "players":[{"id":2,"landmarks":vec![json!({"x":0.3,"y":0.9,"visibility":1});33]}]});
        let check = |data: &Value| {
            Timeline::default().accept(&mut serde_json::from_value(data.clone()).unwrap(), 4000.0)
        };
        assert_eq!(check(&raw), Ok(true));
        raw["players"][0]["landmarks"][0]["z"] = json!(-0.15);
        assert_eq!(check(&raw), Ok(true));
        raw["players"][0]["landmarks"][0]["z"] = json!(4);
        assert!(check(&raw).is_err());
    }
}
