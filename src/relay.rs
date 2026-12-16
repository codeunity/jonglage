//! A single scoreboard controls the session. Each phone has an independent
//! scoring stream and an optional JPEG stream. No network I/O occurs while
//! the hub is locked, so a slow preview cannot block a score.

use crate::packets::{Command, Observation, Report, Timeline, fraction};
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    sync::{mpsc, oneshot},
    time::{interval, timeout},
};

#[derive(Default, Clone)]
pub struct Relay(Arc<Mutex<Hub>>);

#[derive(Default)]
struct Hub {
    laptop: Option<Client>,
    recording: bool,
    phones: HashMap<String, Phone>,
    names: HashMap<String, String>,
}

struct Phone {
    name: String,
    link: Client,
    status: Option<Message>,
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

    fn clear_previews(&mut self) {
        self.camera = None;
        self.viewer = None;
    }
}

impl Hub {
    fn attach(&mut self, endpoint: &Endpoint, client: Client) -> Result<(), CloseFrame> {
        match endpoint {
            Endpoint::Laptop => {
                if let Some(old) = self.laptop.take() {
                    old.replace();
                }
                self.recording = false;
                for (id, phone) in &mut self.phones {
                    phone.clear_previews();
                    let peer = phone.peer(id, true);
                    client.send(peer.clone());
                    if let Some(status) = &phone.status {
                        client.send(status.clone());
                    }
                    phone.link.send(peer);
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
                let phone = Phone {
                    name,
                    link: client,
                    status: None,
                    camera: None,
                    viewer: None,
                };
                let peer = phone.peer(id, self.laptop.is_some());
                phone.link.send(peer.clone());
                if let Some(laptop) = &self.laptop {
                    laptop.send(peer);
                }
                if self.recording {
                    phone
                        .link
                        .send(text(json!({"type":"recording","active":true})));
                }
                self.phones.insert(id.clone(), phone);
            }
            Endpoint::Viewer(id) | Endpoint::Camera(id) => {
                let Some(phone) = self.phones.get_mut(id).filter(|_| self.laptop.is_some()) else {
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
                    phone.link.send(phone.peer(id, false));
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
    fn route(
        &self,
        endpoint: &Endpoint,
        tx: &mpsc::Sender<Message>,
        timeline: &mut Timeline,
        msg: Message,
    ) -> Result<(), ()> {
        match (endpoint, msg) {
            (Endpoint::Camera(id), Message::Binary(image)) if image.starts_with(&[0xff, 0xd8]) => {
                let hub = self.0.lock().unwrap();
                if hub.current(endpoint, tx)
                    && let Some(viewer) = &hub.phones[id].viewer
                {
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
            (Endpoint::Phone(id), Message::Text(data)) => {
                let now = now_ms();
                let mut observation: Observation = serde_json::from_str(&data).map_err(|_| ())?;
                if let Observation::Clock { sent_at } = observation {
                    let _ = tx.try_send(text(
                        json!({"type":"clock","sentAt":sent_at,"receivedAt":now}),
                    ));
                    return Ok(());
                }
                if !timeline.accept(&mut observation, now)? {
                    return Ok(());
                }
                let is_status = matches!(observation, Observation::PoseStatus { .. });
                let packet = text(Report { id, observation });
                let mut hub = self.0.lock().unwrap();
                if !hub.current(endpoint, tx) {
                    return Ok(());
                }
                if is_status {
                    hub.phones.get_mut(id).unwrap().status = Some(packet.clone());
                }
                if let Some(laptop) = &hub.laptop {
                    // Bound stale work after a network stall. Reserve space
                    // for status and peer changes even if the viewer is slow.
                    if is_status || laptop.tx.max_capacity() - laptop.tx.capacity() < 8 {
                        laptop.send(packet);
                    }
                }
            }
            _ => return Err(()),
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
        let (tx, mut rx) = mpsc::channel(if preview { 1 } else { 64 });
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
        let mut timeline = Timeline::default();
        let mut heartbeat = interval(Duration::from_secs(10));
        heartbeat.tick().await;
        let mut alive = true;
        loop {
            let next = tokio::select! {
                frame=&mut stopped=>Message::Close(frame.ok()),
                Some(msg)=rx.recv()=>msg,
                _=heartbeat.tick()=>{
                    if !alive {break;}
                    alive=false;
                    Message::Ping(Default::default())
                }
                incoming=socket.recv()=>match incoming {
                    Some(Ok(Message::Pong(_)))=>{alive=true;continue;}
                    Some(Ok(Message::Ping(_)))=>continue,
                    Some(Ok(Message::Close(_)))|Some(Err(_))|None=>break,
                    Some(Ok(packet))=>{
                        if self.route(&endpoint,&tx,&mut timeline,packet).is_ok() {continue;}
                        Message::Close(Some(close(4400,"Invalid message")))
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
