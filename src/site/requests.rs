//! The UI sees only the socket address and an internal row number. A
//! request secret travels in an authorization header, never in the URL.
use std::{
    net::IpAddr,
    time::{Duration, Instant},
};

const LIFETIME: Duration = Duration::from_secs(60);
const MAX_ACTIVE: usize = 4;

#[derive(Default)]
pub(super) struct Requests {
    pub(super) native: bool,
    entries: Vec<Entry>,
    next: u64,
}

struct Entry {
    number: u64,
    ip: IpAddr,
    camera: String,
    secret: String,
    expires: Instant,
    stage: Stage,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Waiting,
    Approved,
    Finished,
}

#[derive(Debug, PartialEq)]
pub(super) enum Reply {
    Pending,
    Granted,
    Cancelled,
    Denied,
    Full,
}

impl Requests {
    pub(super) fn pending(&self, now: Instant) -> Vec<(u64, IpAddr)> {
        self.entries
            .iter()
            .filter(|e| e.stage == Stage::Waiting && now < e.expires)
            .map(|e| (e.number, e.ip))
            .collect()
    }

    pub(super) fn decide(&mut self, number: u64, allow: bool, now: Instant) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.number == number)
            && e.stage == Stage::Waiting
            && now < e.expires
        {
            e.stage = if allow {
                Stage::Approved
            } else {
                Stage::Finished
            };
        }
    }

    pub(super) fn poll(
        &mut self,
        ip: IpAddr,
        camera: &str,
        secret: &str,
        cancel: bool,
        now: Instant,
    ) -> Reply {
        if !self.native || !super::valid_id(secret) || camera == secret {
            return Reply::Denied;
        }
        // Keep completed/expired handles briefly so a delayed packet cannot
        // recreate a dismissed row. Consuming approval is atomic under the lock.
        self.entries.retain(|e| now < e.expires + LIFETIME);
        if let Some(e) = self.entries.iter_mut().find(|e| e.secret == secret) {
            if e.ip != ip || e.camera != camera || now >= e.expires || e.stage == Stage::Finished {
                return Reply::Denied;
            }
            if cancel {
                e.stage = Stage::Finished;
                return Reply::Cancelled;
            }
            if e.stage == Stage::Approved {
                e.stage = Stage::Finished;
                return Reply::Granted;
            }
            return Reply::Pending;
        }
        if cancel {
            return Reply::Denied;
        }
        // One active row per address. Limit *new* requests, never the
        // polling of an existing row or normal paired-camera connections.
        let active = || {
            self.entries
                .iter()
                .filter(|e| now < e.expires && e.stage != Stage::Finished)
        };
        if active().count() >= MAX_ACTIVE
            || active().any(|e| e.ip == ip)
            || self
                .entries
                .iter()
                .filter(|e| e.ip == ip && now < e.expires)
                .count()
                >= 3
            || self.entries.len() >= 32
        {
            return Reply::Full;
        }
        self.next += 1;
        self.entries.push(Entry {
            number: self.next,
            ip,
            camera: camera.to_owned(),
            secret: secret.to_owned(),
            expires: now + LIFETIME,
            stage: Stage::Waiting,
        });
        Reply::Pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_requests_can_wait_but_dismissals_expiry_and_ip_changes_cannot_approve() {
        let mut requests = Requests {
            native: true,
            ..Default::default()
        };
        let now = Instant::now();
        let peer = |i| IpAddr::from([192, 0, 2, i]);
        let secret = |i| format!("{i:032x}");
        let camera = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        for i in 1..=4 {
            assert_eq!(
                requests.poll(peer(i), camera, &secret(i), false, now),
                Reply::Pending
            );
        }
        assert_eq!(requests.pending(now).len(), 4);
        assert_eq!(
            requests.poll(peer(5), camera, &secret(5), false, now),
            Reply::Full
        );
        requests.decide(1, false, now);
        requests.decide(1, true, now);
        assert_eq!(
            requests.poll(peer(1), camera, &secret(1), false, now),
            Reply::Denied
        );
        assert_eq!(
            requests.poll(peer(5), camera, &secret(5), false, now),
            Reply::Pending
        );
        requests.decide(2, true, now);
        assert_eq!(
            requests.poll(peer(3), camera, &secret(2), false, now),
            Reply::Denied
        );
        assert_eq!(
            requests.poll(peer(2), camera, &secret(2), true, now),
            Reply::Cancelled
        );
        assert_eq!(
            requests.poll(peer(2), camera, &secret(2), false, now),
            Reply::Denied
        );
        requests.decide(3, true, now);
        let later = now + LIFETIME;
        assert!(requests.pending(later).is_empty());
        requests.decide(4, true, later);
        for i in 3..=4 {
            assert_eq!(
                requests.poll(peer(i), camera, &secret(i), false, later),
                Reply::Denied
            );
        }
    }
}
