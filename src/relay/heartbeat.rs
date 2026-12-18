//! One outstanding Ping per WebSocket. Only the phone control socket
//! measures RTT. Preview traffic and camera clocks play no part in it.
use super::{Bytes, Message, Relay, mpsc};
use std::time::Duration;
use tokio::time::{Instant, Interval, interval_at};

const PHONE_INTERVAL: Duration = Duration::from_secs(2);
const PONG_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_AGE: Duration = Duration::from_secs(6);

pub(super) struct Heartbeat {
    timer: Interval,
    measure: bool,
    sequence: u64,
    sent: Option<Instant>,
}

impl Heartbeat {
    pub(super) fn new(measure: bool) -> Self {
        let period = if measure {
            PHONE_INTERVAL
        } else {
            PONG_TIMEOUT
        };
        Self {
            timer: interval_at(Instant::now() + period, period),
            measure,
            sequence: 0,
            sent: None,
        }
    }

    pub(super) async fn tick(&mut self) -> Option<Message> {
        self.timer.tick().await;
        self.ping(Instant::now())
    }

    fn ping(&mut self, now: Instant) -> Option<Message> {
        // While a Ping is outstanding the timer is its deadline, so more
        // frequent samples don't shorten the existing disconnect grace.
        if self.sent.is_some() {
            return None;
        }
        self.sent = Some(now);
        self.timer.reset_at(now + PONG_TIMEOUT);
        let payload = if self.measure {
            self.sequence = self.sequence.wrapping_add(1);
            Bytes::copy_from_slice(&self.sequence.to_be_bytes())
        } else {
            Bytes::new()
        };
        Some(Message::Ping(payload))
    }

    pub(super) fn pong(&mut self, payload: &[u8], now: Instant) -> Option<Duration> {
        let sent = self.sent?;
        let elapsed = now.duration_since(sent);
        if elapsed >= PONG_TIMEOUT {
            return None;
        }
        // Keep accepting empty legacy Pongs for liveness, but only time
        // an echo of this socket's outstanding sequence number.
        if self.measure && !payload.is_empty() && payload != self.sequence.to_be_bytes() {
            return None;
        }
        self.sent = None;
        self.timer.reset_at(sent + self.timer.period());
        (self.measure && !payload.is_empty()).then_some(elapsed)
    }
}

#[derive(Clone, Copy)]
pub(super) struct RoundTrip {
    at: Instant,
    ms: f64,
}

impl RoundTrip {
    fn recent(self, now: Instant) -> Option<f64> {
        (now.duration_since(self.at) < MAX_AGE).then_some(self.ms)
    }
}

impl Relay {
    /// Smoothed WebSocket Ping/Pong RTT in milliseconds, including socket
    /// scheduling and buffering even when tracking uses QUIC. Returns None
    /// until a matching echo arrives and after six seconds without one.
    pub fn round_trip_ms(&self, id: &str) -> Option<f64> {
        self.0
            .lock()
            .unwrap()
            .phones
            .get(id)?
            .round_trip?
            .recent(Instant::now())
    }

    pub(super) fn record_round_trip(
        &self,
        id: &str,
        tx: &mpsc::Sender<Message>,
        now: Instant,
        elapsed: Duration,
    ) {
        let mut hub = self.0.lock().unwrap();
        let Some(phone) = hub
            .phones
            .get_mut(id)
            .filter(|p| p.link.tx.same_channel(tx))
        else {
            return;
        };
        let sample = elapsed.as_secs_f64() * 1000.0;
        let ms = match phone.round_trip.and_then(|rtt| rtt.recent(now)) {
            Some(previous) => previous + 0.25 * (sample - previous),
            None => sample,
        };
        phone.round_trip = Some(RoundTrip { at: now, ms });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_time_the_current_echo_and_allow_slow_pongs() {
        let mut phone = Heartbeat::new(true);
        let start = Instant::now();
        let Message::Ping(first) = phone.ping(start).unwrap() else {
            panic!()
        };
        assert!(!first.is_empty());
        let delay = Duration::from_micros(12_500);
        assert_eq!(phone.pong(&first, start + delay), Some(delay));
        assert_eq!(phone.pong(&first, start + delay), None);

        let next = start + PHONE_INTERVAL;
        let Message::Ping(second) = phone.ping(next).unwrap() else {
            panic!()
        };
        assert_ne!(first, second);
        assert_eq!(phone.pong(&first, next + delay), None);
        let slow = PHONE_INTERVAL + delay;
        assert_eq!(phone.pong(&second, next + slow), Some(slow));
    }

    #[tokio::test]
    async fn legacy_pongs_keep_the_socket_alive_without_manufacturing_rtt() {
        for measure in [true, false] {
            let mut heartbeat = Heartbeat::new(measure);
            let start = Instant::now();
            let Message::Ping(payload) = heartbeat.ping(start).unwrap() else {
                panic!()
            };
            assert_eq!(payload.is_empty(), !measure);
            assert_eq!(heartbeat.pong(&[], start + Duration::from_millis(1)), None);
            let next = start + heartbeat.timer.period();
            let Message::Ping(unanswered) = heartbeat.ping(next).unwrap() else {
                panic!()
            };
            assert_eq!(heartbeat.pong(&unanswered, next + PONG_TIMEOUT), None);
            assert!(heartbeat.ping(next + PONG_TIMEOUT).is_none());
        }
    }
}
