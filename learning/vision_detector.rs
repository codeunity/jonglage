//! Offline only. Replay a burst from stdin through two fresh native detectors.
#[path = "../tracker/src/lib.rs"]
#[allow(unused_imports, dead_code)]
mod tracker;

use std::io::{self, Read};
use std::time::Instant;

fn main() -> io::Result<()> {
    let hue = std::env::args().nth(1).unwrap().parse::<f64>().unwrap();
    let mut detectors = [191., hue].map(|h| tracker::NativeDetector::new(480, 270, h));
    let mut frame = vec![0; 480 * 270 * 4];
    let mut input = io::stdin().lock();
    let mut stamp = [0; 8];
    while input.read(&mut stamp[..1])? == 1 {
        input.read_exact(&mut stamp[1..])?;
        input.read_exact(&mut frame)?;
        for detector in &mut detectors {
            let start = Instant::now();
            let ball = detector.update(&frame, f64::from_le_bytes(stamp));
            let ms = start.elapsed().as_secs_f64() * 1e3;
            if let Some(b) = ball {
                println!("{} {} {} {ms}", b.x * 480., b.y * 270., b.r * 480.);
            } else {
                println!("0 0 0 {ms}");
            }
        }
    }
    Ok(())
}
