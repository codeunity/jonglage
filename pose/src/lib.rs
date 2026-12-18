//! Native pose inference and camera-local player IDs for a single camera.
mod native;
mod tracks;

use std::time::Instant;

#[derive(Debug, Clone)]
pub struct Person {
    pub id: i64,
    /// Smoothed RGB from visible torso patches, shared with the referee.
    pub shirt: Option<[f64; 3]>,
    /// MediaPipe's 33 landmarks in [normalized x, normalized y, visibility,
    /// depth in metres relative to the hips] order.
    pub landmarks: Vec<[f64; 4]>,
}

/// Keep one instance on the capture worker for the lifetime of its camera.
pub struct Pose {
    model: native::Model,
    tracks: tracks::Tracks,
    crop: Vec<u8>,
}

impl Pose {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            model: native::Model::new()?,
            tracks: tracks::Tracks::default(),
            crop: Vec::new(),
        })
    }

    /// Detect people in a tightly packed, upright RGBA image.
    pub fn detect(
        &mut self,
        rgba: &[u8],
        width: usize,
        height: usize,
    ) -> Result<Vec<Person>, String> {
        self.detect_at(rgba, width, height, Instant::now())
    }

    /// Keep velocities and identity expiry on the frame clock even when
    /// scheduling of the inference worker is irregular.
    pub fn detect_at(
        &mut self,
        rgba: &[u8],
        width: usize,
        height: usize,
        captured: Instant,
    ) -> Result<Vec<Person>, String> {
        let people = if width >= 320 && width as f64 >= height as f64 * 1.4 {
            self.wide_frame(rgba, width, height)?
        } else {
            self.model.detect(rgba, width, height)?
        };
        Ok(self.tracks.assign(people, rgba, width, height, captured))
    }

    // The model downsamples to a square. Two overlapping crops preserve
    // smaller players at the back. Prefer the less clipped observation
    // when the same torso appears in both crops.
    fn wide_frame(
        &mut self,
        rgba: &[u8],
        w: usize,
        h: usize,
    ) -> Result<Vec<Vec<[f64; 4]>>, String> {
        native::check_frame(rgba, w, h)?;
        let width = (5 * w + 4) / 8;
        let crop = &mut self.crop;
        let mut detections = Vec::new();
        for offset in [0, w - width] {
            crop.clear();
            crop.reserve(width * h * 4);
            for row in rgba.chunks_exact(4 * w) {
                crop.extend_from_slice(&row[offset * 4..(offset + width) * 4]);
            }
            for mut points in self.model.detect(crop, width, h)? {
                let center = [11, 12, 23, 24].map(|i| points[i][0]).iter().sum::<f64>() / 4.;
                if (offset > 0 && center < 0.07) || (offset == 0 && center > 0.93) {
                    continue;
                }
                for p in &mut points {
                    p[0] = (offset as f64 + p[0] * width as f64) / w as f64;
                }
                detections.push(((center - 0.5).abs(), points));
            }
        }
        crop.clear();
        detections.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(detections.into_iter().map(|(_, points)| points).collect())
    }
}

#[cfg(all(test, target_os = "windows", target_arch = "x86_64"))]
mod tests {
    use super::*;
    #[test]
    fn blank_frame_has_no_people() {
        let mut pose = Pose::new().unwrap();
        assert!(
            pose.detect(&vec![0; 480 * 270 * 4], 480, 270)
                .unwrap()
                .is_empty()
        );
        assert!(pose.detect(&[0; 4], 480, 270).is_err());
        assert!(pose.detect(&[0; 4], usize::MAX, 2).is_err());
    }
}
