use super::*;

struct Sandbox(PathBuf);
impl Sandbox {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("jonglage-setup-{:016x}", getrandom::u64().unwrap()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn devices(n: u32) -> Vec<Device> {
    (0..n)
        .map(|id| {
            Device::new(
                id,
                &format!("Camera {id}"),
                &id.to_string(),
                calibration::laptop_profile(),
            )
        })
        .collect()
}

#[test]
fn shared_placements_form_a_chain_and_both_checks_cover_all_cameras() {
    let all = devices(4);
    let mut coverage = Coverage(vec![3, 3, 3, 6, 6, 12, 12, 12, 3, 12]);
    coverage.validate(&all).unwrap();
    coverage.record(9, 3);
    assert!(coverage.validate(&all).unwrap_err().contains("Camera 2"));
    coverage.record(9, 12);
    coverage.record(3, 3);
    assert!(
        coverage
            .validate(&all)
            .unwrap_err()
            .contains("neighbouring")
    );
    // Reject a capture before the wizard can reach a dead end.
    assert!(Coverage(vec![3; 5]).validate(&all).is_ok());
    assert!(Coverage(vec![3; 6]).validate(&all).is_err());
    // One remaining training placement can still establish a second overlap.
    assert!(
        Coverage(vec![3, 3, 3, 6, 12, 12, 12])
            .validate(&all)
            .is_ok()
    );
    assert!(
        Coverage(vec![3, 3, 3, 3, 12, 12, 12])
            .validate(&all)
            .is_err()
    );
}

#[test]
fn a_retake_commits_a_whole_placement_or_nothing() {
    let dir = Sandbox::new();
    let ds = devices(3);
    let pending = dir.0.join("pending");
    let floor = dir.0.join("room/floor");
    let file = |i: usize| format!("{}.jpg", ds[i].key);
    let attempt = |value: u8, indices: &[usize]| {
        fs::create_dir_all(&pending).unwrap();
        for i in 0..ds.len() {
            fs::write(pending.join(file(i)), [value]).unwrap();
        }
        let accepted: Vec<_> = indices.iter().map(|&i| ds[i].key.clone()).collect();
        commit(&dir.0, 0, None, Coverage::default(), &ds, &accepted)
    };
    assert!(attempt(1, &[1]).is_err());
    assert!(!floor.exists());
    assert!(matches!(attempt(2, &[0, 1]), Ok(Output::Saved(3))));
    assert!(attempt(3, &[1]).is_err());
    assert_eq!(fs::read(floor.join(file(1))).unwrap(), [2]);
    assert!(matches!(attempt(4, &[1, 2]), Ok(Output::Saved(6))));
    assert!(!floor.join(file(0)).exists());
    for i in [1, 2] {
        assert_eq!(fs::read(floor.join(file(i))).unwrap(), [4]);
    }
    assert!(!dir.0.join("previous").exists());
    assert!(!pending.exists());
}

fn remote(jpeg: Result<Vec<u8>, String>) -> Shot {
    let (tx, rx) = mpsc::channel();
    tx.send(jpeg.map(|data| STANDARD.encode(data))).unwrap();
    Shot::Remote(rx)
}
#[test]
fn a_failed_camera_leaves_no_pending_images() {
    let dir = Sandbox::new();
    let ds = devices(2);
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut bytes)
        .encode_image(&image::RgbImage::new(192, 108))
        .unwrap();
    let shots = vec![
        (ds[0].clone(), remote(Ok(bytes))),
        (ds[1].clone(), remote(Err("stopped".into()))),
    ];
    let result = check(&dir.0, 0, None, Coverage::default(), shots);
    assert!(matches!(result,Err(s) if s=="stopped"));
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
}

#[test]
fn redoing_a_single_lens_preserves_the_room_for_validation() {
    let mut setup = Setup::default();
    setup.lens = vec![CLOSE, CLOSE];
    setup.room = Coverage(vec![3; PLACES.len()]);
    setup.lens[1] = 0;
    assert_eq!(setup.next(), Some(1));
    setup.lens[1] = CLOSE;
    assert!(setup.next().is_none());
    setup.repeat = Some(4);
    assert_eq!(setup.step(), 4);
    setup.repeat = None;
    assert_eq!(setup.step(), PLACES.len());
}

#[test]
#[ignore = "Requires the isolated OpenCV calibration interpreter"]
fn two_camera_wizard_resolves_the_room_and_reuses_camera_lenses() {
    let dir = Sandbox::new();
    // The local fixture is optional. Recreate the same inputs on a fresh
    // checkout from the solver's synthetic camera model.
    let mut fixture = std::env::temp_dir().join("jonglage-wizard-e2e");
    if !fixture.join("room/check-high/b.jpg").is_file() {
        fixture = dir.0.join("fixture");
        let generated = Command::new(python())
            .current_dir(tool(""))
            .args([
                "-B",
                "-c",
                r#"
import sys
from pathlib import Path
from test_calibration import lens_images, room_images
base = Path(sys.argv[1])
for key in 'ab':
    lens_images(base / 'lens' / key)
room_images(base / 'room')
for index, name in enumerate(sys.argv[2:], 1):
    (base / 'room' / f'p{index}').rename(base / 'room' / name)
"#,
            ])
            .arg(&fixture)
            .args(PLACES[1..TRAIN].iter().map(|(name, _)| name))
            .output()
            .unwrap();
        assert!(
            generated.status.success(),
            "{}",
            String::from_utf8_lossy(&generated.stderr)
        );
    }
    let file = dir.0.join("published.json");
    let ds = devices(2);
    let shot = |index: usize, path: PathBuf| {
        let jpeg = fs::read(path).unwrap();
        let data = if index == 0 {
            let rgba = image::load_from_memory(&jpeg).unwrap().into_rgba8();
            Shot::Local(Arc::new(rgba.into_raw()))
        } else {
            remote(Ok(jpeg))
        };
        (ds[index].clone(), data)
    };
    for (i, key) in ["a", "b"].iter().enumerate() {
        for n in 0..CLOSE {
            let path = fixture.join("lens").join(key).join(format!("{n}.jpg"));
            check(&dir.0, 0, Some(n), Coverage::default(), vec![shot(i, path)]).unwrap();
        }
    }
    let mut coverage = Coverage::default();
    for (index, (place, _)) in PLACES.iter().enumerate() {
        let folder = fixture.join("room").join(place);
        let shots = vec![shot(0, folder.join("a.jpg")), shot(1, folder.join("b.jpg"))];
        let Output::Saved(mask) = check(&dir.0, index, None, coverage.clone(), shots).unwrap()
        else {
            panic!("missing capture")
        };
        assert_eq!(mask, 3);
        coverage.record(index, mask);
    }
    let Output::Solved(room) = solve(&dir.0, 170., &ds, &file).unwrap() else {
        panic!("missing result")
    };
    assert!(room.valid());
    assert!(room.quality["holdoutRmsPx"].as_f64().unwrap() < 1.);
    fs::remove_dir_all(dir.0.join("lens")).unwrap();
    let Output::Solved(again) = solve(&dir.0, 170., &ds, &file).unwrap() else {
        panic!("missing second result")
    };
    assert!(again.valid());
    let saved = fs::read(&file).unwrap();
    fs::remove_dir_all(dir.0.join("room/check-high")).unwrap();
    assert!(solve(&dir.0, 170., &ds, &file).is_err());
    assert_eq!(fs::read(file).unwrap(), saved);
}
