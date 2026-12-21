//! J1 tracking packets, little endian. See public/tracking-wire.js.
//! The framing is independent per datagram or WebSocket message so samples
//! can be dropped on a congested network without invalidating the next.
use super::{Appearance, Ball, Observation, Player, Point, Stamp, Stats};

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], ()> {
        let (bytes, rest) = self.0.split_first_chunk().ok_or(())?;
        self.0 = rest;
        Ok(*bytes)
    }

    fn byte(&mut self) -> Result<u8, ()> {
        Ok(self.take::<1>()?[0])
    }

    fn boolean(&mut self) -> Result<bool, ()> {
        match self.byte()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(()),
        }
    }

    fn number(&mut self) -> Result<f64, ()> {
        let n = f64::from_le_bytes(self.take()?);
        n.is_finite().then_some(n).ok_or(())
    }

    fn u16(&mut self) -> Result<u16, ()> {
        Ok(u16::from_le_bytes(self.take()?))
    }

    fn player(&mut self) -> Result<Player, ()> {
        let id = i32::from_le_bytes(self.take()?) as i64;
        let shirt = self
            .boolean()?
            .then(|| self.take::<3>())
            .transpose()?
            .map(|s| s.map(f64::from));
        let flags = self.byte()?;
        let appearance = if flags == 0 {
            None
        } else if flags & 128 != 0 {
            Some(Appearance {
                shirt: (flags & 1 != 0).then(|| self.take()).transpose()?,
                pants: (flags & 2 != 0).then(|| self.take()).transpose()?,
                shoes: (flags & 4 != 0).then(|| self.take()).transpose()?,
                long_sleeves: (flags & 8 != 0).then(|| self.boolean()).transpose()?,
                long_pants: (flags & 16 != 0).then(|| self.boolean()).transpose()?,
                build: (flags & 32 != 0)
                    .then(|| self.u16())
                    .transpose()?
                    .map(|v| v as f64 / 1000.),
                height: (flags & 64 != 0)
                    .then(|| self.u16())
                    .transpose()?
                    .map(|v| v as f64 / 1000.),
            })
        } else {
            return Err(());
        };
        let mut landmarks = Vec::with_capacity(33);
        for _ in 0..33 {
            let x = self.u16()? as f64 / 10000.;
            let y = self.u16()? as f64 / 10000.;
            let visibility = self.u16()? as f64 / 10000.;
            let depth = i16::from_le_bytes(self.take()?);
            let z = (depth != i16::MIN).then_some(depth as f64 / 1000.);
            landmarks.push(Point {
                x,
                y,
                visibility,
                z,
            });
        }
        Ok(Player {
            id,
            shirt,
            appearance,
            landmarks,
        })
    }

    fn frame(&mut self, stamp: Stamp, flags: u8) -> Result<Observation, ()> {
        // A hit requires a ball, a hit time requires a hit and the WASM
        // bit describes a telemetry sample. Reject contradictory flags.
        if !matches!(flags & 7, 0 | 1 | 3 | 7)
            || (flags & (16 | 32 | 128) != 0 && flags & 8 == 0)
            || (flags & 64 != 0 && flags & 32 == 0)
        {
            return Err(());
        }
        let result = if flags & 1 == 0 {
            None
        } else {
            Some(Ball {
                x: self.number()?,
                y: self.number()?,
                r: self.number()?,
                confidence: self.number()?,
                hit: flags & 2 != 0,
                hit_time: (flags & 4 != 0).then(|| self.number()).transpose()?,
            })
        };
        let stats = if flags & 8 == 0 {
            None
        } else {
            Some(Stats {
                wasm: flags & 16 != 0,
                frame_ms: self.number()?,
                pose_ms: self.number()?,
                fps: self.number()?,
                pose_fps: self.number()?,
                send_age_ms: (flags & 32 != 0).then(|| self.number()).transpose()?,
                capture_time_available: (flags & 32 != 0).then_some(flags & 64 != 0),
                readback_ms: (flags & 128 != 0).then(|| self.number()).transpose()?,
            })
        };
        Ok(Observation::Frame {
            stamp,
            result,
            stats,
        })
    }
}

impl Observation {
    pub fn decode(data: &[u8]) -> Result<Self, ()> {
        let mut reader = Reader(data);
        if reader.take()? != *b"J1" {
            return Err(());
        }
        let kind = reader.byte()?;
        let flags = reader.byte()?;
        let stamp = Stamp {
            width: reader.u16()?,
            height: reader.u16()?,
            captured_at: reader.number()?,
            epoch: u32::from_le_bytes(reader.take()?) as u64,
        };
        let frame = match kind {
            1 => reader.frame(stamp, flags)?,
            2 if flags <= 6 => Self::Pose {
                stamp,
                players: (0..flags)
                    .map(|_| reader.player())
                    .collect::<Result<_, _>>()?,
            },
            _ => return Err(()),
        };
        // Geometry, capture age and epoch checks run in Timeline::accept
        // for the original JSON format and for binary packets alike.
        reader.0.is_empty().then_some(frame).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packets::Timeline;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde_json::Value;

    fn fixture(name: &str) -> Vec<u8> {
        let fixtures: Value =
            serde_json::from_str(include_str!("../../test/fixtures/tracking-wire.json")).unwrap();
        STANDARD.decode(fixtures[name].as_str().unwrap()).unwrap()
    }

    #[test]
    fn optional_send_timing_keeps_old_packets_readable() {
        for (extra, expected) in [(0, None), (32, Some(false)), (96, Some(true))] {
            let mut data = fixture("frame");
            data[3] |= extra;
            if expected.is_some() {
                data.extend_from_slice(&35.25f64.to_le_bytes());
            }
            let Observation::Frame { stats: Some(s), .. } = Observation::decode(&data).unwrap()
            else {
                panic!()
            };
            assert_eq!(s.capture_time_available, expected);
            assert_eq!(s.send_age_ms, expected.map(|_| 35.25));
            assert_eq!(s.readback_ms, None);
            data[3] |= 128;
            assert!(Observation::decode(&data).is_err());
            data.extend_from_slice(&8.75f64.to_le_bytes());
            let Observation::Frame { stats: Some(s), .. } = Observation::decode(&data).unwrap()
            else {
                panic!()
            };
            assert_eq!(s.send_age_ms, expected.map(|_| 35.25));
            assert_eq!(s.readback_ms, Some(8.75));
        }
        let mut data = fixture("frame");
        data[3] |= 64;
        assert!(Observation::decode(&data).is_err());
        data[3] |= 32;
        assert!(Observation::decode(&data).is_err());
    }

    #[test]
    fn readback_requires_stats_and_cannot_exceed_detector_duration() {
        let mut data = fixture("frame");
        data[3] = 128;
        data.truncate(20);
        data.extend_from_slice(&1f64.to_le_bytes());
        assert!(Observation::decode(&data).is_err());
        for ms in [-1f64, 12.26] {
            let mut data = fixture("frame");
            data[3] |= 128;
            data.extend_from_slice(&ms.to_le_bytes());
            let mut frame = Observation::decode(&data).unwrap();
            assert!(
                Timeline::default()
                    .accept(&mut frame, 1_797_512_345_679.)
                    .is_err()
            );
        }
    }

    #[test]
    fn phone_encoder_preserves_frame_and_pose_precision() {
        const CAPTURE: f64 = 1_797_512_345_678.125;
        let mut timeline = Timeline::default();
        let mut frame = Observation::decode(&fixture("frame")).unwrap();
        assert!(timeline.accept(&mut frame, CAPTURE + 200.).unwrap());
        let Observation::Frame {
            stamp,
            result: Some(ball),
            stats: Some(stats),
        } = frame
        else {
            panic!()
        };
        assert_eq!(
            (stamp.width, stamp.height, stamp.epoch, stamp.captured_at),
            (1280, 720, 295, CAPTURE)
        );
        assert_eq!(
            (ball.x, ball.y, ball.r, ball.confidence),
            (0.12678, 0.625, 0.022, 0.93878)
        );
        assert!(ball.hit && stats.wasm);
        assert_eq!(ball.hit_time, Some(CAPTURE - 67.125));
        assert_eq!(
            (stats.frame_ms, stats.pose_ms, stats.fps, stats.pose_fps),
            (12.25, 34.5, 29.625, 8.)
        );

        let mut pose = Observation::decode(&fixture("pose")).unwrap();
        assert!(timeline.accept(&mut pose, CAPTURE + 620.).unwrap());
        let Observation::Pose { players, .. } = pose else {
            panic!()
        };
        assert_eq!(players.len(), 2);
        let first = &players[0];
        assert_eq!((first.id, first.shirt), (-5, Some([20., 30., 237.])));
        let a = first.appearance.as_ref().unwrap();
        assert_eq!(
            (a.shirt, a.pants, a.shoes),
            (Some([1, 2, 3]), Some([111, 0, 10]), Some([34, 230, 220]))
        );
        assert_eq!(
            (a.long_sleeves, a.long_pants, a.build, a.height),
            (Some(false), Some(true), Some(0.884), Some(1.034))
        );
        for (i, p) in first.landmarks.iter().enumerate() {
            assert_eq!(
                (p.x, p.y, p.visibility, p.z),
                (
                    i as f64 / 100.,
                    0.7892,
                    0.9432,
                    Some((i as f64 - 16.) / 1000.)
                )
            );
        }
        let second = &players[1];
        assert_eq!((second.id, second.shirt), (540, None));
        assert!(second.appearance.is_none() && second.landmarks.iter().all(|p| p.z.is_none()));
    }

    #[test]
    fn malformed_packets_cannot_change_tracking_state() {
        for name in ["frame", "pose"] {
            let mut data = fixture(name);
            for end in 0..data.len() {
                assert!(Observation::decode(&data[..end]).is_err());
            }
            data.push(0);
            assert!(Observation::decode(&data).is_err());
        }
        for (offset, byte) in [(0, 0), (1, 0), (2, 3), (3, 2), (3, 5), (3, 16), (3, 32)] {
            let mut data = fixture("frame");
            data[offset] = byte;
            assert!(Observation::decode(&data).is_err());
        }
        let mut data = fixture("frame");
        data[52..60].copy_from_slice(&f64::NAN.to_le_bytes());
        assert!(Observation::decode(&data).is_err());
        let mut pose = fixture("pose");
        pose[44..46].copy_from_slice(&10001u16.to_le_bytes());
        let mut invalid = Observation::decode(&pose).unwrap();
        assert!(
            Timeline::default()
                .accept(&mut invalid, 1_797_512_345_679.)
                .is_err()
        );
    }
}
