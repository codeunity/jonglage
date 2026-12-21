//! Dedicated replies to a local, one-shot setup request. Never go through
//! the scoring queue or the preview decoder. Replacement closes pending requests.
use super::*;
use serde::Deserialize;
use std::sync::mpsc as sync;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Profile {
    pub width: u32,
    pub height: u32,
    pub lens: String,
}
impl Profile {
    fn valid(&self) -> bool {
        (1..=16384).contains(&self.width)
            && (1..=16384).contains(&self.height)
            && (1..=80).contains(&self.lens.len())
            && self
                .lens
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }
}
pub(super) struct Pending {
    request: u64,
    profile: Profile,
    reply: sync::Sender<Result<String, String>>,
}
#[derive(Deserialize)]
struct MessageType<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
}
#[derive(Deserialize)]
struct Still {
    request: u64,
    error: Option<String>,
    jpeg: Option<String>,
    #[serde(flatten)]
    profile: Option<Profile>,
}
impl Relay {
    #[cfg(feature = "desktop")]
    pub fn profile(&self, id: &str) -> Option<Profile> {
        self.0.lock().unwrap().phones.get(id)?.profile.clone()
    }
    #[cfg(feature = "desktop")]
    pub fn hold_profile(&self, id: &str, profile: &Profile) {
        if let Some(p) = self
            .0
            .lock()
            .unwrap()
            .phones
            .get(id)
            .filter(|p| p.profile.as_ref() == Some(profile))
        {
            p.link
                .send(text(json!({"type":"calibrated","lens":profile.lens})));
        }
    }
    #[cfg(feature = "desktop")]
    pub fn still(
        &self,
        id: &str,
        profile: &Profile,
        request: u64,
    ) -> Result<sync::Receiver<Result<String, String>>, String> {
        let mut hub = self.0.lock().unwrap();
        let p = hub
            .phones
            .get_mut(id)
            .filter(|p| p.profile.as_ref() == Some(profile))
            .ok_or("Camera changed. Reopen setup.")?;
        let (reply, rx) = sync::channel();
        p.link
            .tx
            .try_send(text(json!({"type":"calibrate","request":request})))
            .map_err(|_| "Phone is busy. Try again.")?;
        p.still = Some(Pending {
            request,
            profile: profile.clone(),
            reply,
        });
        Ok(rx)
    }
    pub(super) fn calibration_message(
        &self,
        id: &str,
        tx: &mpsc::Sender<Message>,
        data: &str,
    ) -> Result<bool, ()> {
        if data.len() > 2 * 1024 * 1024 {
            return Err(());
        }
        let kind: MessageType = serde_json::from_str(data).map_err(|_| ())?;
        match kind.kind {
            "profile" if data.len() <= 512 => {
                let profile: Profile = serde_json::from_str(data).map_err(|_| ())?;
                if !profile.valid() {
                    return Err(());
                }
                let mut hub = self.0.lock().unwrap();
                if let Some(p) = hub
                    .phones
                    .get_mut(id)
                    .filter(|p| p.link.tx.same_channel(tx))
                {
                    if p.profile.as_ref() != Some(&profile) {
                        p.still = None;
                    }
                    p.profile = Some(profile);
                }
            }
            "calibration" => {
                let frame: Still = serde_json::from_str(data).map_err(|_| ())?;
                let mut hub = self.0.lock().unwrap();
                if let Some(p) = hub
                    .phones
                    .get_mut(id)
                    .filter(|p| p.link.tx.same_channel(tx))
                    && p.still.as_ref().is_some_and(|s| s.request == frame.request)
                {
                    let s = p.still.take().unwrap();
                    let value = match (frame.profile, frame.jpeg) {
                        (Some(f), Some(jpeg))
                            if f.valid()
                                && f.lens == s.profile.lens
                                && f.width.max(f.height) <= 1920
                                && (f.width as f64 / f.height as f64
                                    - s.profile.width as f64 / s.profile.height as f64)
                                    .abs()
                                    < 0.005 =>
                        {
                            Ok(jpeg)
                        }
                        _ => Err(frame
                            .error
                            .unwrap_or_else(|| "Lens changed. Try again.".to_string())
                            .chars()
                            .take(120)
                            .collect()),
                    };
                    let _ = s.reply.send(value);
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
