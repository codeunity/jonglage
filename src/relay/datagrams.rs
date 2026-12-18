//! Optional WebTransport path for disposable tracking samples. Trust is
//! bootstrapped by the paired control connection. No independent pairing,
//! camera registration, or remote service is available over UDP.
use super::{Client, Observation, Relay, now_ms, text};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use std::{
    io,
    net::{SocketAddr, SocketAddrV4},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{sync::Semaphore, time::timeout};
use wtransport::{Connection, Endpoint, Identity, ServerConfig, endpoint::IncomingSession};

#[derive(Default)]
pub(super) struct Link {
    ticket: Option<String>,
    connection: Option<Connection>,
    last_sample: Option<Instant>,
    last_ack: Option<Instant>,
}

impl Drop for Link {
    fn drop(&mut self) {
        if let Some(connection) = &self.connection {
            connection.close(0u8.into(), b"Pairing ended");
        }
    }
}

impl Link {
    pub(super) fn offer(&mut self, hash: Option<[u8; 32]>) -> Option<Value> {
        *self = Self::default(); // revoke even an unused ticket on reconnect
        let hash = hash?;
        let mut nonce = [0; 24];
        getrandom::fill(&mut nonce).ok()?;
        self.ticket = Some(URL_SAFE_NO_PAD.encode(nonce));
        Some(json!({"hash":hash, "ticket":self.ticket}))
    }

    pub(super) fn active(&self) -> bool {
        self.connection.is_some()
    }

    pub(super) fn received(&mut self, connection: usize, control: &Client) -> Result<(), ()> {
        if self.connection.as_ref().map(Connection::stable_id) != Some(connection) {
            return Err(());
        }
        let now = Instant::now();
        self.last_sample = Some(now);
        if self
            .last_ack
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(300))
        {
            control.send(text(json!({"type":"datagramAck"})));
            self.last_ack = Some(now);
        }
        Ok(())
    }
}

impl Relay {
    pub fn using_datagrams(&self, id: &str) -> bool {
        self.0
            .lock()
            .unwrap()
            .phones
            .get(id)
            .and_then(|phone| phone.datagrams.last_sample)
            .is_some_and(|last| last.elapsed() < Duration::from_millis(1200))
    }

    pub fn start_datagrams(&self, host: SocketAddrV4) -> io::Result<()> {
        self.bind_datagrams(host).map(|_| ())
    }

    pub(super) fn bind_datagrams(&self, host: SocketAddrV4) -> io::Result<SocketAddr> {
        // A separate short-lived key satisfies the browser certificate
        // pinning lifetime limit without invalidating the saved HTTPS link.
        let identity = Identity::self_signed([host.ip().to_string()]).map_err(io::Error::other)?;
        let hash = *identity.certificate_chain().as_slice()[0].hash().as_ref();
        let config = ServerConfig::builder()
            .with_bind_address(host.into())
            .with_identity(identity)
            .build();
        let server = Endpoint::server(config)?;
        let address = server.local_addr()?;
        let origin = Arc::new(format!("https://{address}"));
        self.0.lock().unwrap().datagram_hash = Some(hash);
        let relay = self.clone();
        tokio::spawn(async move {
            let slots = Arc::new(Semaphore::new(32));
            loop {
                let incoming = server.accept().await;
                let Ok(slot) = slots.clone().try_acquire_owned() else {
                    continue;
                };
                let relay = relay.clone();
                let origin = origin.clone();
                tokio::spawn(async move {
                    let _slot = slot;
                    relay.receive(incoming, &origin).await;
                });
            }
        });
        Ok(address)
    }

    async fn receive(&self, incoming: IncomingSession, origin: &str) {
        let Ok(Ok(request)) = timeout(Duration::from_secs(5), incoming).await else {
            return;
        };
        let ticket = request.path().strip_prefix("/tracking/");
        let id = if ticket.is_some()
            && request.origin() == Some(origin)
            && origin.strip_prefix("https://") == Some(request.authority())
        {
            self.0
                .lock()
                .unwrap()
                .phones
                .iter()
                .find(|(_, p)| p.datagrams.ticket.as_deref() == ticket)
                .map(|(id, _)| id.clone())
        } else {
            None
        };
        let Some(id) = id else {
            request.forbidden().await;
            return;
        };
        let ticket = ticket.unwrap().to_owned();
        let Ok(Ok(connection)) = timeout(Duration::from_secs(5), request.accept()).await else {
            return;
        };
        let tx = {
            // Atomically consume the same ticket we just checked. Another
            // socket could have replaced the camera during the handshake.
            let mut hub = self.0.lock().unwrap();
            let Some(phone) = hub
                .phones
                .get_mut(&id)
                .filter(|p| p.datagrams.ticket.as_ref() == Some(&ticket))
            else {
                connection.close(1u8.into(), b"Ticket expired");
                return;
            };
            phone.datagrams.ticket = None;
            phone.datagrams.connection = Some(connection.clone());
            phone.link.tx.clone()
        };
        let session = connection.stable_id();
        while let Ok(packet) = connection.receive_datagram().await {
            let received_at = now_ms();
            if packet.as_ref() == [0] {
                let _ = tx.try_send(text(json!({"type":"datagramAck"})));
                continue;
            }
            let Ok(observation) = Observation::decode(&packet) else {
                break;
            };
            if self
                .observe(&id, &tx, Some(session), observation, received_at)
                .is_err()
            {
                break;
            }
        }
        let mut hub = self.0.lock().unwrap();
        if let Some(phone) = hub.phones.get_mut(&id)
            && phone
                .datagrams
                .connection
                .as_ref()
                .map(Connection::stable_id)
                == Some(session)
        {
            phone.datagrams = Link::default();
        }
    }
}
