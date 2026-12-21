//! Explicit, local calibration. OpenCV only runs during setup, off the UI,
//! capture and referee threads. Images are never sent to any external service.
use super::*;
use crate::{
    calibration::{self, Rig},
    relay::Profile,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{path::Path, process::Command};

#[cfg(test)]
mod tests;

const CLOSE: usize = 10;
const TRAIN: usize = 8;

const PLACES: [(&str, &str); 10] = [
    (
        "floor",
        "Lay the square face up at the play centre. Point the arrow toward the clock wall.",
    ),
    (
        "left",
        "Move left and hold the square at knee height, tilted toward two cameras.",
    ),
    (
        "right",
        "Move right and hold it at waist height. Keep all four corners visible.",
    ),
    (
        "far",
        "Near the clock wall, tilt the square toward another pair at chest height.",
    ),
    (
        "near",
        "Toward the desks, hold the square at shoulder height.",
    ),
    (
        "diagonal",
        "Turn to the other diagonal and hold it at knee height.",
    ),
    (
        "high",
        "Hold the board above your head, facing two cameras.",
    ),
    (
        "middle",
        "Return to the centre at waist height. Include any cameras with fewer views.",
    ),
    (
        "check-floor",
        "Lay it flat at least half a metre from the first floor spot. Include cameras that still need a check.",
    ),
    (
        "check-high",
        "Check height. Hold it at chest level in a new spot, seen by at least two cameras.",
    ),
];

#[derive(Clone, PartialEq)]
struct Device {
    id: u32,
    name: String,
    remote: String,
    profile: Profile,
    key: String,
}
impl Device {
    fn new(id: u32, name: &str, remote: &str, profile: Profile) -> Self {
        Self {
            id,
            name: name.into(),
            remote: remote.into(),
            key: calibration::key(remote, &profile),
            profile,
        }
    }
}
enum Output {
    Saved(u8),
    Solved(Rig),
}
type ResultJob = Result<Output, String>;
#[derive(Default)]
pub(super) struct Setup {
    pub hd: bool,
    devices: Vec<Device>,
    skipped: Vec<u32>,
    // A cached lens is identified by the sensor, crop and stream profile.
    lens: Vec<usize>,
    redo: bool,
    root: PathBuf,
    room: Coverage,
    repeat: Option<usize>,
    mm: f64,
    deadline: Option<f64>,
    task: Option<mpsc::Receiver<ResultJob>>,
    worker: Option<thread::JoinHandle<()>>,
    message: String,
}
impl Setup {
    fn next(&self) -> Option<usize> {
        self.lens.iter().position(|&n| n < CLOSE)
    }
    fn step(&self) -> usize {
        self.repeat.unwrap_or(self.room.0.len())
    }
    fn begin(&mut self, devices: Vec<Device>, rig: &Rig) -> io::Result<()> {
        let parent = home().join("setup");
        fs::create_dir_all(&parent)?;
        let nonce = getrandom::u64().map_err(|e| io::Error::other(e.to_string()))?;
        let root = parent.join(format!("{nonce:016x}"));
        // Never reuse another instance's files, including after a crash.
        fs::create_dir(&root)?;
        self.root = root;
        self.lens = devices
            .iter()
            .map(|d| {
                if !self.redo && rig.cameras.contains_key(&d.key) {
                    CLOSE
                } else {
                    0
                }
            })
            .collect();
        self.devices = devices;
        self.message.clear();
        Ok(())
    }
    fn run(&mut self, ctx: &egui::Context, work: impl FnOnce() -> ResultJob + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.task = Some(rx);
        let ctx = ctx.clone();
        self.worker = Some(thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        }));
    }
    fn clear(&mut self) {
        // The user can exit during a phone reply. Wait at shutdown so the
        // worker cannot recreate a directory after its photos were cleared.
        if let Some(task) = self.worker.take() {
            let _ = task.join();
        }
        self.task = None;
        if self.root.parent() == Some(home().join("setup").as_path()) {
            let _ = fs::remove_dir_all(&self.root);
        }
        self.root = PathBuf::new();
        self.deadline = None;
        self.devices.clear();
        self.lens.clear();
        self.room.0.clear();
        self.repeat = None;
    }
}

// Each placement records which of the selected devices saw the marker.
// The mask order is fixed at Begin, independent of temporary connection IDs.
#[derive(Default, Clone)]
struct Coverage(Vec<u8>);
impl Coverage {
    fn count(&self, i: usize, checks: bool) -> usize {
        self.0
            .iter()
            .enumerate()
            .filter(|(index, mask)| (*index >= TRAIN) == checks && **mask & (1 << i) != 0)
            .count()
    }
    fn record(&mut self, step: usize, mask: u8) {
        if step == self.0.len() {
            self.0.push(mask)
        } else {
            self.0[step] = mask
        }
    }
    fn validate(&self, devices: &[Device]) -> Result<(), String> {
        let remaining = TRAIN.saturating_sub(self.0.len());
        for (i, d) in devices.iter().enumerate() {
            if self.count(i, false) + remaining < 3 {
                return Err(format!(
                    "Include {} in this view. Every camera needs three positions before the checks.",
                    d.name
                ));
            }
            if self.0.len() == PLACES.len() && self.count(i, true) == 0 {
                return Err(format!("Include {} in a floor or height check.", d.name));
            }
        }
        // A chain of neighbouring cameras is sufficient, provided each
        // link has two shared positions. No all-camera shot is required.
        let mut reached = 1u8;
        loop {
            let before = reached;
            for i in 0..devices.len() {
                if reached & (1 << i) == 0 {
                    continue;
                }
                for j in 0..devices.len() {
                    let pair = (1 << i) | (1 << j);
                    let shared = self
                        .0
                        .iter()
                        .take(TRAIN)
                        .filter(|m| **m & pair == pair)
                        .count();
                    if shared + remaining >= 2 {
                        reached |= 1 << j;
                    }
                }
            }
            if before == reached {
                break;
            }
        }
        if let Some(i) = (0..devices.len()).find(|i| reached & (1 << i) == 0) {
            return Err(format!(
                "Include {} with a neighbouring camera. Each link needs two shared positions.",
                devices[i].name
            ));
        }
        Ok(())
    }
}
impl Drop for Setup {
    fn drop(&mut self) {
        self.clear();
    }
}

fn tool(name: &str) -> PathBuf {
    // Installed shortcuts may start the app outside the project. Resolve
    // against the executable, independent of the current working directory.
    if let Ok(exe) = std::env::current_exe()
        && let Some(root) =
            exe.ancestors().skip(1).take(4).find(|p| {
                p.join("Jonglage.cmd").is_file() && p.join("calibration/solve.py").is_file()
            })
    {
        return root.join("calibration").join(name);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("calibration")
        .join(name)
}
fn python() -> PathBuf {
    std::env::var_os("JONGLAGE_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            home().join("calibration-env").join(if cfg!(windows) {
                "Scripts/python.exe"
            } else {
                "bin/python"
            })
        })
}
fn run_script(script: &str, args: &[PathBuf]) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new(python());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd
        .arg("-B")
        .arg(tool(script))
        .args(args)
        .output()
        .map_err(|e| format!("Calibration needs OpenCV. Run calibration/install.ps1. {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr)
            .trim()
            .chars()
            .rev()
            .take(640)
            .collect::<String>()
            .chars()
            .rev()
            .collect());
    }
    Ok(out.stdout)
}
fn solve(root: &Path, mm: f64, devices: &[Device], file: &Path) -> ResultJob {
    let out = root.join("result.json");
    let mut args = vec![
        root.into(),
        out.clone(),
        "--marker-mm".into(),
        format!("{mm:.2}").into(),
    ];
    if devices
        .iter()
        .any(|d| !root.join("lens").join(&d.key).is_dir())
        && file.exists()
    {
        args.extend(["--prior".into(), file.into()]);
    }
    run_script("solve.py", &args).map_err(|mut error| {
        for d in devices {
            error = error.replace(&d.key, &d.name);
        }
        error
    })?;
    let rig: Rig = serde_json::from_slice(&fs::read(out).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if !rig.valid()
        || devices.len() != rig.cameras.len()
        || !devices.iter().all(|d| {
            rig.cameras
                .get(&d.key)
                .is_some_and(|l| l.matches(d.profile.width, d.profile.height))
        })
    {
        return Err(
            "The solved cameras do not match this setup. Check the lens and orientation.".into(),
        );
    }
    save(file, &rig).map_err(|e| e.to_string())?;
    Ok(Output::Solved(rig))
}

enum Shot {
    Local(Arc<Vec<u8>>),
    Remote(mpsc::Receiver<Result<String, String>>),
}
fn check(
    root: &Path,
    step: usize,
    index: Option<usize>,
    coverage: Coverage,
    shots: Vec<(Device, Shot)>,
) -> ResultJob {
    // Keep an attempt isolated from earlier shots. Even a failed validation
    // or a timeout after the first JPEG must leave no rejected photos.
    let dir = root.join("pending");
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let result = inspect(&dir, index, &shots).and_then(|valid| {
        let devices = shots.into_iter().map(|(d, _)| d).collect::<Vec<_>>();
        commit(root, step, index, coverage, &devices, &valid)
    });
    match fs::remove_dir_all(&dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(format!(
            "Could not clear the rejected photos. Discard setup and try again. {e}"
        )),
        _ => result,
    }
}
fn inspect(
    dir: &Path,
    index: Option<usize>,
    shots: &[(Device, Shot)],
) -> Result<Vec<String>, String> {
    let mut args: Vec<PathBuf> = vec![if index.is_some() {
        "lens".into()
    } else {
        "room".into()
    }];
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    for (device, shot) in shots {
        let path = dir.join(format!("{}.jpg", device.key));
        let data = match shot {
            Shot::Local(pixels) => {
                let mut bytes = Vec::new();
                let rgba = image::RgbaImage::from_raw(1280, 720, (**pixels).clone())
                    .ok_or("Invalid webcam image")?;
                let rgb = image::DynamicImage::ImageRgba8(rgba).into_rgb8();
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 96)
                    .encode_image(&rgb)
                    .map_err(|e| e.to_string())?;
                bytes
            }
            Shot::Remote(rx) => {
                let data = rx
                    .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                    .map_err(|_| {
                        format!("{} did not answer. Reload its camera page.", device.name)
                    })??;
                STANDARD.decode(data).map_err(|_| "Invalid camera data")?
            }
        };
        let reader =
            image::ImageReader::with_format(io::Cursor::new(&data), image::ImageFormat::Jpeg);
        let (w, h) = reader.into_dimensions().map_err(|_| "Invalid JPEG")?;
        let p = &device.profile;
        if w.max(h) > 1920
            || w.min(h) < 64
            || (w as f64 / h as f64 - p.width as f64 / p.height as f64).abs() > 0.005
        {
            return Err("Unexpected camera dimensions. Try again.".into());
        }
        fs::write(&path, data).map_err(|e| e.to_string())?;
        args.push(path);
    }
    serde_json::from_slice(&run_script("check.py", &args)?).map_err(|e| e.to_string())
}
fn commit(
    root: &Path,
    step: usize,
    index: Option<usize>,
    mut coverage: Coverage,
    devices: &[Device],
    valid: &[String],
) -> ResultJob {
    let dir = root.join("pending");
    if let Some(n) = index {
        let d = &devices[0];
        if !valid.contains(&d.key) {
            return Err("Move the checkerboard closer, keep it sharp and try again.".into());
        }
        let dest = root.join("lens").join(&d.key);
        fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        fs::rename(
            dir.join(format!("{}.jpg", d.key)),
            dest.join(format!("{n:02}.jpg")),
        )
        .map_err(|e| e.to_string())?;
        return Ok(Output::Saved(1));
    }
    let mut mask = 0u8;
    for (i, d) in devices.iter().enumerate() {
        if valid.contains(&d.key) {
            mask |= 1 << i;
        } else {
            fs::remove_file(dir.join(format!("{}.jpg", d.key))).map_err(|e| e.to_string())?;
        }
    }
    if mask.count_ones() < 2 {
        return Err(
            "Fewer than two clear views. Face the square toward a pair and hold it still.".into(),
        );
    }
    coverage.record(step, mask);
    coverage.validate(devices)?;
    // Publish the entire position together. A valid retry can use another
    // camera pair, so overwriting individual image files would mix poses.
    let room = root.join("room");
    fs::create_dir_all(&room).map_err(|e| e.to_string())?;
    let old = root.join("previous");
    let dest = room.join(PLACES[step].0);
    let replacing = dest.exists();
    if replacing {
        fs::rename(&dest, &old).map_err(|e| e.to_string())?;
    }
    if let Err(e) = fs::rename(dir, &dest) {
        if replacing {
            fs::rename(old, dest).map_err(|e| e.to_string())?;
        }
        return Err(e.to_string());
    }
    if replacing {
        fs::remove_dir_all(old).map_err(|e| e.to_string())?;
    }
    Ok(Output::Saved(mask))
}

impl Dashboard {
    pub(super) fn setup_mode(&mut self, setup: bool) {
        self.setup.hd = false;
        let mut live = self.worker.live.lock().unwrap();
        let Some(cap) = &live.capture else { return };
        if cap.setup == setup {
            self.setup.hd = setup;
            return;
        }
        let name = cap.device.clone();
        let epoch = live.epoch.clone();
        let old = live.camera(None);
        drop(live);
        drop(old);
        epoch.fetch_add(1, Ordering::Release);
        match Capture::start_mode(&name, epoch, setup) {
            Ok(cap) => {
                self.worker.live.lock().unwrap().camera(Some(cap));
                self.setup.hd = setup;
            }
            Err(e) => self.inputs.error = Some(e),
        }
    }
    pub(super) fn poll_setup(&mut self) {
        if self.dialog != Some(Dialog::Room) {
            self.setup.deadline = None;
        }
        let Some(rx) = &self.setup.task else { return };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("Setup worker stopped.".into()),
        };
        self.setup.task = None;
        // The worker has finished touching the files. It may still be
        // calling request_repaint, so never join it from the paint callback.
        self.setup.worker = None;
        self.setup.message = match result {
            Err(e) => e,
            Ok(Output::Saved(mask)) => {
                let names = if let Some(i) = self.setup.next() {
                    self.setup.lens[i] += 1;
                    vec![self.setup.devices[i].name.clone()]
                } else {
                    let step = self.setup.step();
                    self.setup.room.record(step, mask);
                    self.setup.repeat = None;
                    self.setup
                        .devices
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| mask & (1 << i) != 0)
                        .map(|(_, d)| d.name.clone())
                        .collect()
                };
                format!("Captured · {}", names.join(", "))
            }
            Ok(Output::Solved(rig)) => {
                let n = rig.cameras.len();
                let error = rig.quality["holdoutRmsPx"]
                    .as_f64()
                    .map(|e| format!(" · check error {e:.1} px"))
                    .unwrap_or_default();
                self.worker.live.lock().unwrap().install_rig(rig);
                self.replay.reset_room();
                self.setup.clear();
                self.setup_mode(false);
                let pause = if self.board.paused {
                    " · Press Space to resume"
                } else {
                    ""
                };
                self.message = Some(format!("Room ready · {n} cameras{error}{pause}"));
                if self.dialog == Some(Dialog::Room) {
                    self.dialog = None;
                }
                String::new()
            }
        };
    }
    fn shoot(&mut self, ui: &Ui, now: f64) -> Result<(), String> {
        let mut shots = vec![];
        let next = self.setup.next();
        let index = next.map(|i| self.setup.lens[i]);
        for (i, d) in self.setup.devices.iter().enumerate() {
            if next.is_some_and(|n| i != n) {
                continue;
            }
            let shot = if d.id == 0 {
                let s = self.worker.live.lock().unwrap();
                let (_, pixels) = s
                    .setup_still
                    .as_ref()
                    .filter(|(t, _)| now - t < 300.)
                    .ok_or("Waiting for the laptop camera.")?;
                Shot::Local(pixels.clone())
            } else {
                Shot::Remote(self.server.relay.still(&d.remote, &d.profile, now as u64)?)
            };
            shots.push((d.clone(), shot));
        }
        let root = self.setup.root.clone();
        let step = self.setup.step();
        let coverage = self.setup.room.clone();
        self.setup
            .run(ui.ctx(), move || check(&root, step, index, coverage, shots));
        Ok(())
    }
    pub(super) fn room_setup(&mut self, ui: &mut Ui, now: f64) {
        let s = self.worker.live.lock().unwrap();
        let rig = s.rig.clone();
        let webcam = s.capture.as_ref().map(|c| c.device.clone());
        drop(s);
        let mut available = vec![];
        for (&id, c) in &self.board.cameras {
            if !c.fresh(now) {
                continue;
            }
            let cam = if id == 0 {
                webcam
                    .as_ref()
                    .map(|w| Device::new(id, "Laptop", w, calibration::laptop_profile()))
            } else {
                self.server
                    .relay
                    .profile(&c.remote)
                    .map(|p| Device::new(id, &c.name, &c.remote, p))
            };
            if let Some(d) = cam {
                available.push(d);
            } else {
                ui.weak(format!("Reload {} to enable calibration.", c.name));
            }
        }
        let busy = self.setup.task.is_some();
        let start = self.setup.devices.is_empty();
        if start {
            ui.label("Print both A4 pages at actual size (100%) and mount them back to back on a flat board. Verify the 100 mm lines. Enter the outside width of the large black square.");
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                if Control::new("Open A4 PDF")
                    .icon("box")
                    .button(ui, &self.assets, "pdf")
                {
                    #[cfg(windows)]
                    if let Err(e) = Command::new("explorer.exe")
                        .arg(tool("Jonglage-A4.pdf"))
                        .spawn()
                    {
                        self.setup.message = e.to_string();
                    }
                }
                ui.label("Black square");
                if self.setup.mm == 0. {
                    self.setup.mm = 170.;
                }
                ui.add(
                    egui::DragValue::new(&mut self.setup.mm)
                        .range(140.0..=185.0)
                        .speed(0.1)
                        .suffix(" mm"),
                );
            });
            ui.separator();
            ui.label("Choose 2–4 live cameras");
            for d in &available {
                let mut selected = !self.setup.skipped.contains(&d.id);
                let cached = rig.cameras.contains_key(&d.key);
                let label = if cached {
                    "saved lens"
                } else {
                    "10 close views"
                };
                if ui
                    .checkbox(
                        &mut selected,
                        format!(
                            "{}  ·  {} × {}  ·  {label}",
                            d.name, d.profile.width, d.profile.height
                        ),
                    )
                    .changed()
                {
                    self.setup.skipped.retain(|id| *id != d.id);
                    if !selected {
                        self.setup.skipped.push(d.id)
                    }
                }
            }
            if rig.valid() {
                ui.checkbox(&mut self.setup.redo, "Measure saved lenses again");
            }
            available.retain(|d| !self.setup.skipped.contains(&d.id));
            ui.separator();
            if available.len() < 2 {
                ui.colored_label(WARM, "Select at least two cameras. If a connected phone is missing, reload its camera page.");
            } else if available.len() > 4 {
                ui.colored_label(WARM, "Select up to four cameras.");
            }
            ui.label("1. Checkerboard side · Take ten close shots per new lens. Vary the tilt and distance. Keep the same lens, zoom and orientation.");
            ui.label("2. Large square side · Fix the cameras in place. Start on the floor at the centre, arrow toward the clock wall. Follow the prompts for eight positions and two checks.");
            ui.label("3. Keep all four corners visible to at least two cameras at each position. Hold still until capture finishes. Choose Check and save, then press Space to resume play.");
            ui.weak("Setup pauses play. Camera stills stay on the laptop until completion, discard or exit. Reopen this panel to continue. Only the measurements are kept. A selected laptop feed switches to setup resolution temporarily.");
            let enabled = (2..=4).contains(&available.len())
                && self.board.recording.is_none()
                && self.board.paused
                && python().is_file();
            if !python().is_file() {
                ui.colored_label(ORANGE, "Install OpenCV first with calibration/install.ps1.");
            }
            if self.board.recording.is_some() {
                ui.label("Finish recording before starting setup.");
            }
            ui.horizontal_wrapped(|ui| {
                if !self.board.paused
                    && Control::new("Pause play").button(ui, &self.assets, "pause-room")
                {
                    self.act(Action::Pause, now);
                }
                if Control::new("Begin setup")
                    .enabled(enabled)
                    .kind(Kind::Primary)
                    .button(ui, &self.assets, "begin-room")
                {
                    if let Err(e) = self.setup.begin(available, &rig) {
                        self.setup.message = format!("Could not prepare the setup folder. {e}");
                    } else if self.setup.devices.iter().any(|d| d.id == 0) {
                        self.setup_mode(true);
                    }
                }
                if Control::new("Cameras")
                    .icon("video")
                    .button(ui, &self.assets, "room-cameras")
                {
                    self.dialog = Some(Dialog::Cameras);
                }
            });
        } else {
            let next = self.setup.next();
            let step = self.setup.step();
            let done = next.is_none() && step == PLACES.len();
            let title = if let Some(i) = next {
                format!(
                    "Lens · {}   {}/10",
                    self.setup.devices[i].name,
                    self.setup.lens[i] + 1
                )
            } else if !done {
                format!("Room · position {}/10", step + 1)
            } else {
                "Ready to check the room".into()
            };
            ui.label(egui::RichText::new(title).font(bold(20.)).color(WHITE));
            if let Some(i) = next {
                let prompt = [
                    "Face the lens, filling most of the view.",
                    "Tilt the board to the left.",
                    "Tilt it to the right.",
                    "Tilt the top away.",
                    "Tilt the bottom away.",
                    "Move to the top left.",
                    "Move to the top right.",
                    "Move to the lower left.",
                    "Move to the lower right.",
                    "Centre it again at a different distance.",
                ];
                ui.label(format!("Checkerboard side. {}", prompt[self.setup.lens[i]]));
            } else if !done {
                ui.label(format!("Large square side. {}", PLACES[step].1));
            } else {
                ui.label("The two check positions verify the camera fit. Your previous calibration stays active if the check fails.");
            }
            let mut missing = Vec::new();
            for d in &mut self.setup.devices {
                if let Some(now) = available.iter().find(|a| a.key == d.key) {
                    // Phones that reconnect keep their lens profile but receive a new tile ID.
                    d.id = now.id;
                    d.name.clone_from(&now.name);
                } else {
                    missing.push(d.name.clone());
                }
            }
            let ready = missing.is_empty() && self.board.paused && self.board.recording.is_none();
            if !ready {
                self.setup.deadline = None;
                if !missing.is_empty() {
                    let names = missing.join(", ");
                    ui.colored_label(ORANGE,format!("Restore the original lens and orientation for {names} or discard setup to start over."));
                }
                if self.board.recording.is_some() {
                    ui.colored_label(ORANGE, "Finish recording to continue calibration.");
                }
                ui.horizontal_wrapped(|ui| {
                    if !self.board.paused
                        && Control::new("Pause play").button(ui, &self.assets, "pause-continue")
                    {
                        self.act(Action::Pause, now);
                    }
                    if Control::new("Cameras").icon("video").button(
                        ui,
                        &self.assets,
                        "room-cameras",
                    ) {
                        self.dialog = Some(Dialog::Cameras);
                    }
                });
            }
            let needs_hd = self.setup.devices.iter().any(|d| d.id == 0) && !self.setup.hd;
            if needs_hd && ready {
                self.setup_mode(true);
            }
            if next.is_none() && !done {
                ui.weak(if step<TRAIN {
                    "Each camera needs three positions. Capture two together at least twice to link them."
                }else {
                    "Include each camera in at least one of the two check positions."
                });
            }
            if !done {
                let width = ui.available_width();
                ui.horizontal(|ui| {
                    for (i, d) in self.setup.devices.iter().enumerate() {
                        if next.is_some_and(|n| i != n) {
                            continue;
                        }
                        let tile = (width / self.setup.devices.len() as f32 - 12.).min(240.);
                        let size = if next.is_some() {
                            vec2(width.min(440.), 235.)
                        } else {
                            vec2(tile, 135.)
                        };
                        ui.vertical(|ui| {
                            ui.set_width(size.x);
                            if let Some(feed) =
                                self.feeds.get(&d.id).filter(|feed| now - feed.at < 1400.)
                            {
                                let original = feed.texture.size_vec2();
                                let factor = (size.x / original.x).min(size.y / original.y);
                                ui.image((feed.texture.id(), original * factor));
                            }
                            ui.weak(&d.name);
                            if next.is_none() {
                                let checks = step >= TRAIN;
                                let n = self.setup.room.count(i, checks);
                                let goal = if checks { 1 } else { 3 };
                                ui.colored_label(
                                    if n >= goal { GREEN } else { LIGHT },
                                    format!("{} / {goal} clear", n.min(goal)),
                                );
                            }
                        });
                    }
                });
            }
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(if done {
                        "Checking camera geometry…"
                    } else {
                        "Checking board visibility…"
                    });
                });
            } else if let Some(deadline) = self.setup.deadline {
                ui.heading(format!(
                    "Hold still · {:.0}",
                    ((deadline - now) / 1000.).ceil().max(0.)
                ));
                if now - deadline > 1500. {
                    self.setup.deadline = None;
                    self.setup.message =
                        "The timer expired while the app was inactive. Try again.".into();
                } else if Control::new("Cancel timer").button(ui, &self.assets, "cancel-timer") {
                    self.setup.deadline = None;
                } else if now >= deadline {
                    self.setup.deadline = None;
                    if let Err(e) = self.shoot(ui, now) {
                        self.setup.message = e;
                    }
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    if !done {
                        for (label, delay) in [("Capture in 5 s", 5000.), ("Capture now", 0.)] {
                            if Control::new(label)
                                .enabled(ready && !needs_hd)
                                .kind(if delay > 0. {
                                    Kind::Primary
                                } else {
                                    Kind::Plain
                                })
                                .button(ui, &self.assets, label)
                            {
                                self.setup.deadline = Some(now + delay);
                                self.setup.message.clear();
                            }
                        }
                    } else if Control::new("Check and save")
                        .kind(Kind::Primary)
                        .enabled(ready)
                        .button(ui, &self.assets, "solve")
                    {
                        let (root, mm, devices) = (
                            self.setup.root.clone(),
                            self.setup.mm,
                            self.setup.devices.clone(),
                        );
                        self.setup.run(ui.ctx(), move || {
                            solve(&root, mm, &devices, &home().join("room-v1.json"))
                        });
                    }
                    if let Some(i) = next
                        && self.setup.lens[i] > 0
                        && Control::new("Back").button(ui, &self.assets, "lens-back")
                    {
                        self.setup.lens[i] -= 1;
                        self.setup.message.clear();
                    }
                    if self.setup.repeat.is_some()
                        && Control::new("Cancel retake").button(ui, &self.assets, "cancel-retake")
                    {
                        self.setup.repeat = None;
                        self.setup.message.clear();
                    }
                    if Control::new("Discard setup").button(ui, &self.assets, "discard") {
                        self.setup.clear();
                        self.setup_mode(false);
                        self.setup.message.clear();
                    }
                });
                if next.is_none() && self.setup.repeat.is_none() {
                    ui.horizontal_wrapped(|ui| {
                        if !self.setup.room.0.is_empty() {
                            egui::ComboBox::from_id_salt("retake-position")
                                .selected_text("Retake position")
                                .show_ui(ui, |ui| {
                                    for (i, (place, _)) in
                                        PLACES.iter().take(self.setup.room.0.len()).enumerate()
                                    {
                                        if ui
                                            .selectable_label(false, format!("{} · {place}", i + 1))
                                            .clicked()
                                        {
                                            self.setup.repeat = Some(i);
                                            self.setup.message.clear();
                                        }
                                    }
                                });
                        }
                        egui::ComboBox::from_id_salt("redo-lens")
                            .selected_text("Redo lens")
                            .show_ui(ui, |ui| {
                                for (i, d) in self.setup.devices.iter().enumerate() {
                                    if ui.selectable_label(false, &d.name).clicked() {
                                        self.setup.lens[i] = 0;
                                        self.setup.message.clear();
                                    }
                                }
                            });
                    });
                }
            }
        }
        if !self.setup.message.is_empty() {
            ui.add_space(6.);
            ui.colored_label(LIGHT, &self.setup.message);
        }
    }
}
