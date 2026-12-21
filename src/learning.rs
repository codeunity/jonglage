//! Offline-trained Team referee. A disabled model costs no feature extraction.
//! Only flat, bounded numerical data crosses the Python / live process boundary.
use crate::{game::Game, identity::home};
use ring::digest::{SHA256, digest};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command, time::Instant};

pub const FEATURES: &str = "views,same,changed,repeat,passWidth,tracked,stable,longest,wide,beyond,depth,reliable,compact,kick,header,distance,missing,poseAge,interval,fall,rise,steps,measured,hand,dxBefore,dyBefore,dxNear,dyNear,dxAfter,dyAfter,dxLate,dyLate";
pub const N: usize = 32;
pub fn hash(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Model {
    version: u8,
    #[serde(default)]
    study: Option<String>,
    feature_hash: String,
    classifier: Classifier,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Classifier {
    Margin {
        margin: f64,
        width: f64,
    },
    Dense {
        mean: Box<[f64; N]>,
        scale: Box<[f64; N]>,
        weights: Vec<[f64; N]>,
        bias: Vec<f64>,
        output: Vec<f64>,
        intercept: f64,
    },
    Boosted {
        trees: Vec<Vec<Node>>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    feature: usize,
    threshold: f64,
    left: usize,
    right: usize,
    value: f64,
}

fn bounded(x: f64) -> bool {
    x.is_finite() && x.abs() <= 1e9
}

impl Model {
    fn valid(&self) -> bool {
        self.version == 1
            && self
                .study
                .as_ref()
                .is_none_or(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            && self.feature_hash == hash(FEATURES.as_bytes())
            && match &self.classifier {
                Classifier::Margin { margin, width } => {
                    (-2.0..=2.0).contains(margin) && (5.0..=18.0).contains(width)
                }
                Classifier::Dense {
                    mean,
                    scale,
                    weights,
                    bias,
                    output,
                    intercept,
                } => {
                    (1..=64).contains(&weights.len())
                        && weights.len() == bias.len()
                        && (output.len() == weights.len()
                            || (output.is_empty() && weights.len() == 1))
                        && scale.iter().all(|s| (1e-10..=1e9).contains(s))
                        && mean
                            .iter()
                            .chain(weights.iter().flatten())
                            .chain(bias)
                            .chain(output)
                            .all(|&x| bounded(x))
                        && bounded(*intercept)
                }
                Classifier::Boosted { trees } => {
                    (1..=128).contains(&trees.len())
                        && trees.iter().all(|tree| {
                            (1..=63).contains(&tree.len())
                                && tree.iter().enumerate().all(|(i, n)| {
                                    n.feature < N
                                        && bounded(n.value)
                                        && bounded(n.threshold)
                                        && ((n.left == 0 && n.right == 0)
                                            || (n.left > i
                                                && n.right > i
                                                && n.left < tree.len()
                                                && n.right < tree.len()))
                                })
                        })
                }
            }
    }

    fn read(path: &Path) -> Result<(Self, String), String> {
        let bytes = read_bounded(path)?;
        let model: Model = serde_json::from_slice(&bytes).map_err(|_| "Invalid model data")?;
        if !model.valid() {
            return Err("Incompatible model or feature schema".into());
        }
        Ok((model, hash(&bytes)))
    }

    // Logit >= 0 means count. sklearn trees quantize samples to float32 at prediction.
    fn predict(&self, x: &[f64; N]) -> f64 {
        match &self.classifier {
            Classifier::Margin { margin, width } => {
                let pass = x[4] >= *width
                    && (x[5] >= 2.
                        || x[1] < 4. && (x[0] >= 3. || x[2] >= 1.)
                        || x[4] >= 14. && x[8] >= 2.);
                if x[12] == 0. && (x[2] > x[1] + margin || pass) {
                    1.
                } else {
                    -1.
                }
            }
            Classifier::Dense {
                mean,
                scale,
                weights,
                bias,
                output,
                intercept,
            } => {
                let z: [f64; N] = std::array::from_fn(|i| (x[i] - mean[i]) / scale[i]);
                let layer = weights
                    .iter()
                    .zip(bias)
                    .map(|(row, b)| row.iter().zip(&z).map(|(w, v)| w * v).sum::<f64>() + b);
                intercept
                    + if output.is_empty() {
                        layer.sum::<f64>()
                    } else {
                        layer.zip(output).map(|(v, w)| v.max(0.) * w).sum()
                    }
            }
            Classifier::Boosted { trees } => trees
                .iter()
                .map(|tree| {
                    let mut n = &tree[0];
                    while n.left != 0 {
                        n = &tree[if (x[n.feature] as f32 as f64) <= n.threshold {
                            n.left
                        } else {
                            n.right
                        }];
                    }
                    n.value
                })
                .sum(),
        }
    }
}

fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut data = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(1_048_577).read_to_end(&mut data))
        .map_err(|_| "Local file unavailable")?;
    if data.len() > 1_048_576 {
        return Err("Oversized teaching file".into());
    }
    Ok(data)
}

pub fn check(path: &Path) -> crate::Result<()> {
    use std::io::Read;
    let (model, _) = Model::read(path)?;
    let batch: Vec<[f64; N]> =
        serde_json::from_reader(std::io::stdin().lock().take(16 * 1024 * 1024))?;
    let logits: Vec<_> = batch.iter().map(|x| model.predict(x)).collect();
    serde_json::to_writer(std::io::stdout().lock(), &logits)?;
    Ok(())
}

#[derive(Default)]
pub struct Learning {
    model: Option<Model>,
    id: String,
    active: bool,
    pub trace: Option<Vec<Value>>,
    shadow: Vec<Value>,
}

impl Learning {
    pub fn active_id(&self) -> Option<String> {
        self.active.then(|| self.id.clone())
    }

    pub fn shadow_id(&self) -> Option<String> {
        (!self.active && self.model.is_some()).then(|| self.id.clone())
    }

    pub fn take_shadow(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.shadow)
    }

    pub fn experiment(&mut self, model: Option<&Path>) -> Result<(), String> {
        self.trace = Some(vec![]);
        if let Some(path) = model {
            (self.model, self.id) = Model::read(path).map(|(m, id)| (Some(m), id))?;
            self.active = true;
        }
        Ok(())
    }

    pub fn enabled(&self) -> bool {
        self.trace.is_some() || self.model.is_some()
    }

    pub fn count(
        &mut self,
        t: f64,
        cameras: usize,
        rule: bool,
        x: [f64; N],
        started: Instant,
    ) -> bool {
        if !x.iter().all(|&v| bounded(v)) {
            return rule;
        }
        let logit = self.model.as_ref().map(|model| model.predict(&x));
        let predicted = logit.map_or(rule, |score| score >= 0.);
        let micros = started.elapsed().as_secs_f64() * 1e6;
        if let Some(rows) = &mut self.trace {
            rows.push(
                json!({"time":t,"rule":rule,"x":x,"logit":logit,"us":micros,"cameras":cameras}),
            );
        } else if !self.active && self.shadow.len() < 64 {
            self.shadow.push(json!({"model":self.id,"time":t,"rule":rule,"count":predicted,"cameras":cameras,"us":micros}));
        }
        if self.active { predicted } else { rule }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    id: String,
    mode: String,
    receipt: String,
}

#[derive(Deserialize)]
struct Receipt {
    id: String,
    study: String,
    eligible: bool,
    dependencies: std::collections::BTreeMap<std::path::PathBuf, String>,
}

fn matches_evidence(path: &Path, expected: &str) -> bool {
    use std::io::Read;
    if !path.is_file() {
        return false;
    }
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut sha = ring::digest::Context::new(&SHA256);
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => sha.update(&buf[..n]),
            Err(_) => return false,
        }
    }
    let actual: String = sha
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    actual == expected
}

fn load(root: &Path) -> Result<Option<Learning>, String> {
    let path = root.join("selection.json");
    if !path.exists() {
        return Ok(None);
    }
    let choice: Selection =
        serde_json::from_slice(&read_bounded(&path)?).map_err(|_| "Invalid selection")?;
    let id = &choice.id;
    if id.len() != 64
        || !id.bytes().all(|c| c.is_ascii_hexdigit())
        || !matches!(choice.mode.as_str(), "active" | "shadow")
    {
        return Err("Invalid model selection".into());
    }
    let folder = root.join("models").join(id);
    let bytes = read_bounded(&folder.join("receipt.json"))?;
    let receipt: Receipt = serde_json::from_slice(&bytes).map_err(|_| "Invalid evaluation")?;
    let (model, actual) = Model::read(&folder.join("model.json"))?;
    let active = choice.mode == "active";
    if actual != *id
        || model.study.as_ref() != Some(&receipt.study)
        || receipt.id != actual
        || hash(&bytes) != choice.receipt
        || (active && !receipt.eligible)
        || receipt.dependencies.is_empty()
        || !receipt
            .dependencies
            .iter()
            .all(|(p, digest)| matches_evidence(p, digest))
    {
        return Err("Changed data or incomplete evaluation".into());
    }
    Ok(Some(Learning {
        model: Some(model),
        id: actual,
        active,
        ..Learning::default()
    }))
}

impl Game {
    pub fn load_personal(&mut self) -> String {
        self.learning = Learning::default();
        match load(&home().join("learning")) {
            Ok(Some(learning)) => {
                let mode = if learning.active {
                    "Personal"
                } else {
                    "Shadow"
                };
                let status = format!("{mode} · {}", &learning.id[..8]);
                self.learning = learning;
                status
            }
            Ok(None) => "Standard rules".into(),
            Err(reason) => format!("Standard rules · {reason}"),
        }
    }
}

// The dashboard calls FreeConsole after startup. Windows can leave stale
// standard handles in the process, and even reuse them for unrelated objects.
// Never ask Command::spawn to duplicate those handles for a desktop tool.
pub fn independent_process(program: &Path) -> Command {
    use std::process::Stdio;
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

fn tool_command(action: &str, recording: Option<&Path>) -> Result<Command, String> {
    let python = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(home)
        .join("Jonglage/learning-env/Scripts/python.exe");
    if !python.is_file() || !Path::new("learning/manage.py").is_file() {
        return Err("Run learning\\install.ps1 from the Jonglage folder first".into());
    }
    let mut cmd = independent_process(&python);
    cmd.arg("learning/manage.py")
        .arg(action)
        .env(
            "JONGLAGE_EXE",
            std::env::current_exe().map_err(|e| format!("Cannot locate Jonglage. {e}"))?,
        )
        .env("JONGLAGE_INTERACTIVE", "1");
    if let Some(path) = recording {
        cmd.arg(path);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Review owns a GUI. Text tools reopen their own CONIN$ and CONOUT$.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        cmd.creation_flags(if matches!(action, "review" | "guided") {
            CREATE_NO_WINDOW
        } else {
            CREATE_NEW_CONSOLE
        });
    }
    Ok(cmd)
}

pub fn launch(action: &str, recording: Option<&Path>) -> Result<(), String> {
    tool_command(action, recording)?
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Windows could not start {action}. {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn desktop_tools_spawn_without_inheriting_dead_console_handles() {
        use std::os::windows::process::CommandExt;
        const CHILD: &str = "JONGLAGE_DETACHED_SPAWN_TEST";
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let exe = std::env::current_exe().unwrap();
        if std::env::var_os(CHILD).is_none() {
            // Only the isolated child may modify its process-wide handles.
            let result = Command::new(exe)
                .args([
                    "--exact",
                    "learning::tests::desktop_tools_spawn_without_inheriting_dead_console_handles",
                ])
                .env(CHILD, "1")
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .unwrap();
            assert!(result.success());
            return;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetStdHandle(which: u32, handle: isize) -> i32;
        }
        for stream in [-10i32, -11, -12] {
            // SAFETY: these are STD_INPUT/OUTPUT/ERROR_HANDLE. The test
            // process exits immediately and never dereferences this value.
            assert_ne!(unsafe { SetStdHandle(stream as u32, 0x7fff_fffc) }, 0);
        }
        let result = independent_process(&exe)
            .arg("--list")
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .unwrap();
        assert!(result.success());
    }

    fn model(classifier: Value) -> Model {
        serde_json::from_value(
            json!({"version":1,"featureHash":hash(FEATURES.as_bytes()),"classifier":classifier}),
        )
        .unwrap()
    }

    #[test]
    fn schema_sizes_and_tree_indices_are_checked_before_inference() {
        assert_eq!(FEATURES.split(',').count(), N);
        let mut valid = model(json!({"kind":"margin","margin":0,"width":9}));
        assert!(valid.valid());
        valid.feature_hash.clear();
        assert!(!valid.valid());
        for (left, right) in [(0, 1), (1, 0), (1, 1), (0, 3)] {
            let bad = model(json!({"kind":"boosted","trees":[[
                {"feature":2,"threshold":0,"left":left,"right":right,"value":10}
            ]]}));
            assert!(!bad.valid());
        }
        let zeros = vec![0.; N];
        let bad = model(json!({"kind":"dense","scale":zeros,"mean":zeros,
            "bias":[0],"weights":[zeros],"output":[],"intercept":0}));
        assert!(!bad.valid());
    }

    #[test]
    fn shadow_only_compares_and_activation_requires_matching_receipt_and_source() {
        let root = std::env::temp_dir().join(format!("jonglage-model-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let source = root.join("source");
        fs::write(&source, b"synthetic").unwrap();
        let study = "0".repeat(64);
        let bytes = serde_json::to_vec(
            &json!({"version":1,"study":study,"featureHash":hash(FEATURES.as_bytes()),
            "classifier":{"kind":"margin","margin":0,"width":9}}),
        )
        .unwrap();
        let id = hash(&bytes);
        let dir = root.join("models").join(&id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("model.json"), bytes).unwrap();
        let choose = |mode: &str, eligible: bool| {
            let receipt = serde_json::to_vec(
                &json!({"id":id,"study":study,"dependencies":{(source.to_string_lossy()):hash(b"synthetic")},"eligible":eligible}),
            )
            .unwrap();
            fs::write(dir.join("receipt.json"), &receipt).unwrap();
            crate::identity::save(
                &root.join("selection.json"),
                &json!({"mode":mode,"id":id,"receipt":hash(&receipt)}),
            )
            .unwrap();
        };
        assert!(load(&root).unwrap().is_none());
        choose("shadow", false);
        let mut shadow = load(&root).unwrap().unwrap();
        assert!(shadow.count(1000., 4, true, [0.; N], Instant::now()));
        assert_eq!(shadow.take_shadow()[0]["count"], false);
        assert!(shadow.take_shadow().is_empty());
        choose("active", false);
        assert!(load(&root).is_err());
        choose("active", true);
        let mut active = load(&root).unwrap().unwrap();
        assert!(!active.count(1000., 4, true, [0.; N], Instant::now()));
        assert_eq!(active.active_id(), Some(id));
        fs::write(&source, b"changed").unwrap();
        assert!(load(&root).is_err());
        fs::remove_file(source).unwrap();
        assert!(load(&root).is_err());
        fs::remove_file(root.join("selection.json")).unwrap();
        assert!(load(&root).unwrap().is_none());
        fs::remove_dir_all(root).unwrap();
    }
}
