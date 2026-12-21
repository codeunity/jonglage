//! A single scoreboard controls the session. Each phone has an independent
//! scoring stream and an optional JPEG stream. No network I/O occurs while
//! the hub is locked, so a slow preview cannot block a score.

use crate::packets::{Command, Observation, Report, Timeline, fraction};
use axum::{
    body::Bytes,
    extract::ws::{CloseFrame, Message, WebSocket},
};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    sync::{mpsc, oneshot},
    time::{Instant, timeout},
};
mod calibration;
mod datagrams;
mod heartbeat;
pub use calibration::Profile;
#[cfg(test)]
mod tests;

#[derive(Default, Clone)]
pub struct Relay(Arc<Mutex<Hub>>);

/// Direct delivery to the native scoreboard. No JSON, second socket or
/// image decoding on the scoring path.
#[derive(Clone, Debug)]
pub enum NativeEvent {
    Peer {
        id: String,
        name: String,
        connected: bool,
    },
    Observation {
        id: String,
        observation: Observation,
        /// Unix milliseconds when the relay received the complete message,
        /// before decoding, validation and queuing for the display.
        received_at: f64,
    },
    Preview {
        id: String,
        image: Bytes,
    },
}

// JPEG APP15 metadata written by previewFrame() on the camera. The frame
// stays JPEG-compatible, so the display can decode the original buffer.
pub fn preview_stamp(image: &[u8]) -> Option<(u32, f64)> {
    if image.len() < 28 || !image.starts_with(b"\xff\xd8\xff\xef\0\x18KUP1") {
        return None;
    }
    let epoch = u32::from_be_bytes(image[10..14].try_into().ok()?);
    let captured = f64::from_be_bytes(image[14..22].try_into().ok()?);
    captured.is_finite().then_some((epoch, captured))
}

// Keep space for hits, controls and disconnects even when the display
// stalls. Preview frames are expendable and have the shortest queue.
const CONTROL_QUEUE: usize = 64;
const PREVIEW_LIMIT: usize = 6;
const TRACKING_LIMIT: usize = 16;
const HIT_LIMIT: usize = 48;

fn pending<T>(tx: &mpsc::Sender<T>) -> usize {
    tx.max_capacity() - tx.capacity()
}

#[derive(Default)]
struct Hub {
    laptop: Option<Client>,
    native: Option<mpsc::Sender<NativeEvent>>,
    recording: bool,
    datagram_hash: Option<[u8; 32]>,
    phones: HashMap<String, Phone>,
    names: HashMap<String, String>,
}

struct Phone {
    profile: Option<Profile>,
    still: Option<calibration::Pending>,
    name: String,
    link: Client,
    status: Option<(Observation, f64)>,
    round_trip: Option<heartbeat::RoundTrip>,
    timeline: Timeline,
    datagrams: datagrams::Link,
    camera: Option<Client>,
    viewer: Option<Client>,
}

struct Client {
    tx: mpsc::Sender<Message>,
    stop: oneshot::Sender<CloseFrame>,
}

enum Endpoint {
    Laptop,
    Phone(String),
    Viewer(String),
    Camera(String),
}

fn close(code: u16, reason: &'static str) -> CloseFrame {
    CloseFrame {
        code,
        reason: reason.into(),
    }
}

pub async fn reject(mut socket: WebSocket, code: u16, reason: &'static str) {
    let _ = socket.send(Message::Close(Some(close(code, reason)))).await;
}

fn text(data: impl Serialize) -> Message {
    Message::Text(
        serde_json::to_string(&data)
            .expect("serializable packet")
            .into(),
    )
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        * 1000.0
}

impl Client {
    fn send(&self, msg: Message) {
        let _ = self.tx.try_send(msg);
    }

    fn replace(self) {
        let _ = self.stop.send(close(4409, "Connected elsewhere"));
    }
}

impl Phone {
    fn peer(&self, id: &str, connected: bool) -> Message {
        text(json!({"type":"peer","id":id,"name":self.name,"connected":connected}))
    }

    fn announce(&mut self, id: &str, connected: bool, hash: Option<[u8; 32]>) {
        // Only the authenticated camera receives a one-use upgrade ticket.
        let transport = self.datagrams.offer(hash.filter(|_| connected));
        self.link
            .send(text(json!({"type":"peer","id":id,"name":self.name,
            "connected":connected,"binary":1,"timing":1,"readback":1,"calibration":1,"transport":transport})));
    }

    fn notify(&self, id: &str, tx: &mpsc::Sender<NativeEvent>, connected: bool) {
        let _ = tx.try_send(NativeEvent::Peer {
            id: id.into(),
            name: self.name.clone(),
            connected,
        });
    }

    fn clear_previews(&mut self) {
        self.camera = None;
        self.viewer = None;
    }
}

impl Hub {
    fn connected(&self) -> bool {
        self.laptop.is_some() || self.native.as_ref().is_some_and(|tx| !tx.is_closed())
    }

    fn attach(&mut self, endpoint: &Endpoint, client: Client) -> Result<(), CloseFrame> {
        match endpoint {
            Endpoint::Laptop => {
                if self.native.as_ref().is_some_and(|tx| !tx.is_closed()) {
                    return Err(close(4409, "Native scoreboard active"));
                }
                self.native = None;
                if let Some(old) = self.laptop.take() {
                    old.replace();
                }
                self.recording = false;
                for (id, phone) in &mut self.phones {
                    phone.clear_previews();
                    client.send(phone.peer(id, true));
                    if let Some((status, _)) = &phone.status {
                        client.send(text(Report {
                            id,
                            observation: status.clone(),
                        }));
                    }
                    phone.announce(id, true, self.datagram_hash);
                }
                self.laptop = Some(client);
            }
            Endpoint::Phone(id) => {
                if id.len() != 32
                    || !id
                        .bytes()
                        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
                {
                    return Err(close(4401, "Invalid camera id"));
                }
                if let Some(old) = self.remove_phone(id) {
                    old.link.replace();
                }
                let number = self.names.len() + 1;
                let name = self
                    .names
                    .entry(id.clone())
                    .or_insert_with(|| format!("Phone {number}"))
                    .clone();
                let mut phone = Phone {
                    profile: None,
                    still: None,
                    name,
                    link: client,
                    status: None,
                    round_trip: None,
                    timeline: Timeline::default(),
                    datagrams: datagrams::Link::default(),
                    camera: None,
                    viewer: None,
                };
                phone.announce(id, self.connected(), self.datagram_hash);
                if let Some(tx) = &self.native {
                    phone.notify(id, tx, true);
                }
                if let Some(laptop) = &self.laptop {
                    laptop.send(phone.peer(id, true));
                }
                if self.recording {
                    phone
                        .link
                        .send(text(json!({"type":"recording","active":true})));
                }
                self.phones.insert(id.clone(), phone);
            }
            Endpoint::Viewer(id) | Endpoint::Camera(id) => {
                let connected = self.connected();
                let Some(phone) = self.phones.get_mut(id).filter(|_| connected) else {
                    return Err(close(4404, "Camera unavailable"));
                };
                let slot = if matches!(endpoint, Endpoint::Viewer(_)) {
                    &mut phone.viewer
                } else {
                    &mut phone.camera
                };
                if let Some(old) = slot.replace(client) {
                    old.replace();
                }
            }
        }
        Ok(())
    }

    fn remove_phone(&mut self, id: &str) -> Option<Phone> {
        let phone = self.phones.remove(id)?;
        if let Some(laptop) = &self.laptop {
            laptop.send(phone.peer(id, false));
        }
        if let Some(tx) = &self.native {
            phone.notify(id, tx, false);
        }
        Some(phone)
    }

    // An old socket can close after its replacement was already attached.
    fn current(&self, endpoint: &Endpoint, tx: &mpsc::Sender<Message>) -> bool {
        let link = match endpoint {
            Endpoint::Laptop => self.laptop.as_ref(),
            Endpoint::Phone(id) => self.phones.get(id).map(|p| &p.link),
            Endpoint::Viewer(id) => self.phones.get(id).and_then(|p| p.viewer.as_ref()),
            Endpoint::Camera(id) => self.phones.get(id).and_then(|p| p.camera.as_ref()),
        };
        link.is_some_and(|c| c.tx.same_channel(tx))
    }

    fn detach(&mut self, endpoint: &Endpoint, tx: &mpsc::Sender<Message>) {
        if !self.current(endpoint, tx) {
            return;
        }
        match endpoint {
            Endpoint::Laptop => {
                self.laptop = None;
                self.recording = false;
                for (id, phone) in &mut self.phones {
                    phone.clear_previews();
                    phone.announce(id, false, None);
                }
            }
            Endpoint::Phone(id) => {
                self.remove_phone(id);
            }
            Endpoint::Viewer(id) => self.phones.get_mut(id).unwrap().viewer = None,
            Endpoint::Camera(id) => self.phones.get_mut(id).unwrap().camera = None,
        }
    }

    fn command(&mut self, cmd: Command) -> Result<(), ()> {
        match cmd {
            Command::Recording { active } => {
                self.recording = active;
                let msg = text(json!({"type":"recording","active":active}));
                for phone in self.phones.values() {
                    phone.link.send(msg.clone());
                }
            }
            Command::Reset { id } => {
                let msg = text(json!({"type":"reset"}));
                for (key, phone) in &self.phones {
                    if id.as_ref().is_none_or(|id| id == key) {
                        phone.link.send(msg.clone());
                    }
                }
            }
            Command::Sample { id, x, y } if fraction(x) && fraction(y) => {
                if let Some(phone) = self.phones.get(&id) {
                    phone.link.send(text(json!({"type":"sample","x":x,"y":y})));
                }
            }
            _ => return Err(()),
        }
        Ok(())
    }
}

impl Relay {
    /// Install the sole local consumer before accepting phone connections.
    pub fn native(&self) -> mpsc::Receiver<NativeEvent> {
        let (tx, rx) = mpsc::channel(CONTROL_QUEUE);
        let mut hub = self.0.lock().unwrap();
        if let Some(old) = hub.laptop.take() {
            old.replace();
        }
        hub.recording = false;
        let hash = hub.datagram_hash;
        for (id, phone) in &mut hub.phones {
            phone.clear_previews();
            phone.notify(id, &tx, true);
            if let Some((status, received_at)) = &phone.status {
                let _ = tx.try_send(NativeEvent::Observation {
                    id: id.clone(),
                    observation: status.clone(),
                    received_at: *received_at,
                });
            }
            phone.announce(id, true, hash);
        }
        hub.native = Some(tx);
        rx
    }

    pub fn command(&self, cmd: Command) -> Result<(), ()> {
        self.0.lock().unwrap().command(cmd)
    }

    fn route(
        &self,
        endpoint: &Endpoint,
        tx: &mpsc::Sender<Message>,
        msg: Message,
    ) -> Result<Option<Message>, ()> {
        match (endpoint, msg) {
            (Endpoint::Camera(id), Message::Binary(image)) if image.starts_with(&[0xff, 0xd8]) => {
                let now = now_ms();
                if let Some((_, captured)) = preview_stamp(&image)
                    && !(-180.0..=500.0).contains(&(now - captured))
                {
                    return Ok(None);
                }
                let hub = self.0.lock().unwrap();
                if !hub.current(endpoint, tx) {
                    return Ok(None);
                }
                if let Some(native) = &hub.native {
                    if pending(native) < PREVIEW_LIMIT {
                        let _ = native.try_send(NativeEvent::Preview {
                            id: id.clone(),
                            image,
                        });
                    }
                } else if let Some(viewer) = &hub.phones[id].viewer {
                    viewer.send(Message::Binary(image));
                }
            }
            (Endpoint::Laptop, Message::Text(data)) => {
                let command = serde_json::from_str(&data).map_err(|_| ())?;
                let mut hub = self.0.lock().unwrap();
                if hub.current(endpoint, tx) {
                    hub.command(command)?;
                }
            }
            (Endpoint::Phone(id), data) => {
                let now = now_ms();
                if let Message::Text(payload) = &data
                    && self.calibration_message(id, tx, payload)?
                {
                    return Ok(None);
                }
                let observation: Observation = match data {
                    Message::Text(data) if data.len() <= 32768 => {
                        serde_json::from_str(&data).map_err(|_| ())?
                    }
                    Message::Binary(data) if data.len() <= 32768 => Observation::decode(&data)?,
                    _ => return Err(()),
                };
                if let Observation::Clock { sent_at } = observation {
                    // Answer on this socket immediately. Including both
                    // timestamps lets new phones exclude relay processing
                    // from the round trip, while old phones use receivedAt.
                    return Ok(Some(text(json!({
                        "type": "clock", "sentAt": sent_at,
                        "receivedAt": now, "repliedAt": now_ms()
                    }))));
                }
                self.observe(id, tx, None, observation, now)?;
            }
            _ => return Err(()),
        }
        Ok(None)
    }

    // Both paths share the camera's clock and epoch. Never accept a packet
    // from a previous pairing, QUIC connection or WebSocket.
    fn observe(
        &self,
        id: &str,
        tx: &mpsc::Sender<Message>,
        datagram: Option<usize>,
        mut observation: Observation,
        received_at: f64,
    ) -> Result<(), ()> {
        let mut hub = self.0.lock().unwrap();
        let Some(phone) = hub
            .phones
            .get_mut(id)
            .filter(|p| p.link.tx.same_channel(tx))
        else {
            return Ok(());
        };
        if let Some(connection) = datagram {
            phone.datagrams.received(connection, &phone.link)?;
        }
        let limit = match &observation {
            Observation::Frame {
                stamp,
                result: Some(ball),
                ..
            } if ball.hit => {
                // Later ball frames stay on the reliable stream until this
                // acknowledgement, so a UDP sample can't overtake a hit.
                if phone.datagrams.active() {
                    phone.link.send(text(
                        json!({"type":"hitSeen","capturedAt":stamp.captured_at}),
                    ));
                }
                HIT_LIMIT
            }
            Observation::Frame { .. } | Observation::Pose { .. } => TRACKING_LIMIT,
            _ => CONTROL_QUEUE,
        };
        if !phone.timeline.accept(&mut observation, received_at)? {
            return Ok(());
        }
        if matches!(observation, Observation::PoseStatus { .. }) {
            phone.status = Some((observation.clone(), received_at));
        }
        if let Some(native) = &hub.native {
            if pending(native) < limit {
                let _ = native.try_send(NativeEvent::Observation {
                    id: id.into(),
                    observation,
                    received_at,
                });
            }
        } else if let Some(laptop) = &hub.laptop
            && pending(&laptop.tx) < limit
        {
            // JSON conversion for older browsers can be expensive on pose
            // frames. Never serialize under the hub lock.
            let output = laptop.tx.clone();
            drop(hub);
            let report = text(Report { id, observation });
            let hub = self.0.lock().unwrap();
            if hub
                .phones
                .get(id)
                .is_some_and(|p| p.link.tx.same_channel(tx))
            {
                let _ = output.try_send(report);
            }
        }
        Ok(())
    }

    pub async fn connect(&self, mut socket: WebSocket, phone: bool, preview: bool, id: String) {
        let endpoint = match (phone, preview) {
            (false, false) => Endpoint::Laptop,
            (true, false) => Endpoint::Phone(id),
            (false, true) => Endpoint::Viewer(id),
            (true, true) => Endpoint::Camera(id),
        };
        let (tx, mut rx) = mpsc::channel(if preview { 1 } else { CONTROL_QUEUE });
        let (stop, mut stopped) = oneshot::channel();
        let client = Client {
            tx: tx.clone(),
            stop,
        };
        let attached = self.0.lock().unwrap().attach(&endpoint, client);
        if let Err(frame) = attached {
            let _ = socket.send(Message::Close(Some(frame))).await;
            return;
        }
        let mut heartbeat = heartbeat::Heartbeat::new(matches!(endpoint, Endpoint::Phone(_)));
        loop {
            let next = tokio::select! {
                frame=&mut stopped=>Message::Close(frame.ok()),
                Some(msg)=rx.recv()=>msg,
                ping=heartbeat.tick()=>match ping {
                    Some(ping)=>ping,
                    None=>break,
                },
                incoming=socket.recv()=>match incoming {
                    Some(Ok(Message::Pong(payload)))=>{
                        let now = Instant::now();
                        if let Some(elapsed) = heartbeat.pong(&payload, now)
                            && let Endpoint::Phone(id) = &endpoint
                        {
                            self.record_round_trip(id, &tx, now, elapsed);
                        }
                        continue;
                    }
                    Some(Ok(Message::Ping(_)))=>continue,
                    Some(Ok(Message::Close(_)))|Some(Err(_))|None=>break,
                    Some(Ok(packet))=>match self.route(&endpoint,&tx,packet) {
                        Ok(Some(reply))=>reply,
                        Ok(None)=>continue,
                        Err(())=>Message::Close(Some(close(4400,"Invalid message"))),
                    }
                }
            };
            let closing = matches!(next, Message::Close(_));
            if !matches!(
                timeout(Duration::from_secs(4), socket.send(next)).await,
                Ok(Ok(()))
            ) || closing
            {
                break;
            }
        }
        self.0.lock().unwrap().detach(&endpoint, &tx);
    }
}
