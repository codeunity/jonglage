use super::*;
use serde_json::Value;
use wtransport::{ClientConfig, endpoint::ConnectOptions, tls::Sha256Digest};

const ID: &str = "0123456789abcdef0123456789abcdef";

fn attach(relay: &Relay, endpoint: &Endpoint) -> (mpsc::Sender<Message>, mpsc::Receiver<Message>) {
    let (tx, rx) = mpsc::channel(CONTROL_QUEUE);
    let (stop, _) = oneshot::channel();
    relay
        .0
        .lock()
        .unwrap()
        .attach(
            endpoint,
            Client {
                tx: tx.clone(),
                stop,
            },
        )
        .unwrap();
    (tx, rx)
}

fn json_packet(msg: Message) -> Value {
    serde_json::from_str(msg.into_text().unwrap().as_str()).unwrap()
}

fn sample(time: f64) -> Vec<u8> {
    let mut packet = b"J1\x01\x00".to_vec();
    packet.extend(1280u16.to_le_bytes());
    packet.extend(720u16.to_le_bytes());
    packet.extend(time.to_le_bytes());
    packet.extend(1u32.to_le_bytes());
    packet
}

fn preview(time: f64) -> Bytes {
    let mut jpeg = b"\xff\xd8\xff\xef\0\x18KUP1".to_vec();
    jpeg.extend(1u32.to_be_bytes());
    jpeg.extend(time.to_be_bytes());
    jpeg.extend([0; 6]);
    jpeg.extend([0xff, 0xd9]);
    jpeg.into()
}

#[test]
fn clock_reports_receive_and_reply_times_directly_on_the_originating_socket() {
    let relay = Relay::default();
    let mut display = relay.native();
    let phone = Endpoint::Phone(ID.into());
    let (tx, mut rx) = attach(&relay, &phone);
    display.try_recv().unwrap();
    rx.try_recv().unwrap();
    let start = now_ms();
    let reply = relay
        .route(&phone, &tx, text(json!({"type":"clock","sentAt":123.5})))
        .unwrap()
        .unwrap();
    let end = now_ms();
    let data = json_packet(reply);
    assert_eq!(data["type"], "clock");
    assert_eq!(data["sentAt"], 123.5);
    let received = data["receivedAt"].as_f64().unwrap();
    let replied = data["repliedAt"].as_f64().unwrap();
    assert!((start..=end).contains(&received));
    assert!((received..=end).contains(&replied));
    assert!(rx.is_empty() && display.is_empty());
}

#[test]
fn native_preview_age_and_queue_reserve_for_hits_and_control() {
    let relay = Relay::default();
    let mut display = relay.native();
    let phone = Endpoint::Phone(ID.into());
    let camera = Endpoint::Camera(ID.into());
    let (tx, mut rx) = attach(&relay, &phone);
    let (camera_tx, _) = attach(&relay, &camera);
    assert!(matches!(
        display.try_recv().unwrap(),
        NativeEvent::Peer {
            id, name,
            connected: true,
        } if id == ID && name == "Phone 1"
    ));
    assert_eq!(json_packet(rx.try_recv().unwrap())["binary"], 1);
    let now = now_ms();
    assert_eq!(preview_stamp(&preview(now)), Some((1, now)));
    assert!(preview_stamp(&preview(now)[..24]).is_none());
    relay
        .route(&camera, &camera_tx, Message::Binary(preview(now - 600.)))
        .unwrap();
    assert!(display.is_empty());
    for _ in 0..50 {
        relay
            .route(&camera, &camera_tx, Message::Binary(preview(now)))
            .unwrap();
    }
    assert_eq!(display.len(), PREVIEW_LIMIT);
    for i in 0..50 {
        relay
            .route(
                &phone,
                &tx,
                Message::Binary(sample(now - 70. + i as f64).into()),
            )
            .unwrap();
    }
    assert_eq!(display.len(), TRACKING_LIMIT);
    let hit = json!({"type":"frame","width":1280,"height":720,"epoch":1,"capturedAt":now,
        "receivedAt":123,
        "id":"untrusted","result":{"x":0.2,"y":0.7,"r":0.03,"confidence":0.9,"hit":true}});
    let before = now_ms();
    relay.route(&phone, &tx, text(hit)).unwrap();
    let after = now_ms();
    relay
        .command(Command::Reset {
            id: Some(ID.into()),
        })
        .unwrap();
    assert_eq!(json_packet(rx.try_recv().unwrap())["type"], "reset");
    relay.0.lock().unwrap().detach(&phone, &tx);
    for _ in 0..PREVIEW_LIMIT {
        assert!(matches!(
            display.try_recv().unwrap(),
            NativeEvent::Preview { id, image } if id == ID && preview_stamp(&image) == Some((1, now))
        ));
    }
    for _ in PREVIEW_LIMIT..TRACKING_LIMIT {
        assert!(matches!(
            display.try_recv().unwrap(),
            NativeEvent::Observation {
                id, received_at, observation: Observation::Frame { result: None, .. }
            } if id == ID && (now..=before).contains(&received_at)
        ));
    }
    assert!(matches!(
        display.try_recv().unwrap(),
        NativeEvent::Observation {
            id, received_at, observation: Observation::Frame { result: Some(ball), .. }
        } if id == ID && ball.hit && (before..=after).contains(&received_at)
    ));
    assert!(matches!(
        display.try_recv().unwrap(),
        NativeEvent::Peer {
            connected: false,
            ..
        }
    ));
}

#[test]
fn cached_status_retains_original_arrival_time() {
    let relay = Relay::default();
    let (tx, _) = attach(&relay, &Endpoint::Phone(ID.into()));
    let status = serde_json::from_value(json!({"type":"poseStatus","state":"ready"})).unwrap();
    relay.observe(ID, &tx, None, status, 1234.5).unwrap();
    let mut display = relay.native();
    assert!(matches!(
        display.try_recv().unwrap(),
        NativeEvent::Peer { .. }
    ));
    assert!(matches!(
        display.try_recv().unwrap(),
        NativeEvent::Observation {
            received_at, observation: Observation::PoseStatus { .. }, ..
        } if received_at == 1234.5
    ));
}

#[test]
fn round_trip_expires_and_is_scoped_to_the_current_phone_socket() {
    let relay = Relay::default();
    let phone = Endpoint::Phone(ID.into());
    let (old, _old_rx) = attach(&relay, &phone);
    assert_eq!(relay.round_trip_ms(ID), None);
    let now = Instant::now();
    relay.record_round_trip(
        ID,
        &old,
        now - Duration::from_secs(8),
        Duration::from_millis(99),
    );
    assert_eq!(relay.round_trip_ms(ID), None);
    relay.record_round_trip(
        ID,
        &old,
        now - Duration::from_secs(2),
        Duration::from_millis(10),
    );
    assert_eq!(relay.round_trip_ms(ID), Some(10.));
    relay.record_round_trip(ID, &old, now, Duration::from_millis(30));
    assert_eq!(relay.round_trip_ms(ID), Some(15.));

    let (new, _new_rx) = attach(&relay, &phone);
    assert_eq!(relay.round_trip_ms(ID), None);
    relay.record_round_trip(ID, &new, now, Duration::from_micros(4500));
    relay.record_round_trip(ID, &old, now, Duration::from_millis(90));
    relay.0.lock().unwrap().detach(&phone, &old);
    assert_eq!(relay.round_trip_ms(ID), Some(4.5));
    relay.0.lock().unwrap().detach(&phone, &new);
    assert_eq!(relay.round_trip_ms(ID), None);
}

#[test]
fn browser_host_receives_json_only_and_old_control_sockets_are_ignored() {
    let relay = Relay::default();
    let (_, mut laptop) = attach(&relay, &Endpoint::Laptop);
    let phone = Endpoint::Phone(ID.into());
    let (old, _) = attach(&relay, &phone);
    let (new, _) = attach(&relay, &phone);
    for connected in [true, false, true] {
        let msg = json_packet(laptop.try_recv().unwrap());
        assert_eq!(msg["connected"], connected);
        assert!(msg.get("transport").is_none());
    }
    for tx in [&old, &new] {
        relay
            .route(&phone, tx, Message::Binary(sample(now_ms()).into()))
            .unwrap();
    }
    let report = json_packet(laptop.try_recv().unwrap());
    assert_eq!(report["type"], "frame");
    assert_eq!(report["id"], ID);
    assert!(report.get("receivedAt").is_none());
    assert!(laptop.is_empty());
}

#[tokio::test]
async fn paired_webtransport_on_loopback_shares_timeline_with_wss() {
    timeout(Duration::from_secs(8), async {
        let relay = Relay::default();
        let mut display = relay.native();
        let phone = Endpoint::Phone(ID.into());
        let addr = relay
            .bind_datagrams("127.0.0.1:0".parse().unwrap())
            .unwrap();
        let (tx, mut rx) = attach(&relay, &phone);
        let offer = json_packet(rx.recv().await.unwrap());
        let hash: [u8; 32] = serde_json::from_value(offer["transport"]["hash"].clone()).unwrap();
        let ticket = offer["transport"]["ticket"].as_str().unwrap();
        let origin = format!("https://{addr}");
        let url = format!("{origin}/tracking/{ticket}");
        let config = ClientConfig::builder()
            .with_bind_address("127.0.0.1:0".parse().unwrap())
            .with_server_certificate_hashes([Sha256Digest::new(hash)])
            .build();
        let client = wtransport::Endpoint::client(config).unwrap();
        let request = |origin: &str| {
            ConnectOptions::builder(&url)
                .add_header("origin", origin)
                .build()
        };
        assert!(
            client
                .connect(request("https://different-origin.invalid"))
                .await
                .is_err()
        );
        let connection = client.connect(request(&origin)).await.unwrap();
        connection.send_datagram([0]).unwrap();
        assert_eq!(json_packet(rx.recv().await.unwrap())["type"], "datagramAck");
        assert!(!relay.using_datagrams(ID));
        display.recv().await.unwrap();
        let before = now_ms();
        let data = sample(before - 60.);
        connection.send_datagram(&data).unwrap();
        assert!(matches!(
            display.recv().await.unwrap(),
            NativeEvent::Observation { id, received_at, .. }
                if id == ID && (before..=now_ms()).contains(&received_at)
        ));
        assert!(relay.using_datagrams(ID));
        relay
            .route(&phone, &tx, Message::Binary(data.into()))
            .unwrap();
        assert!(display.is_empty());
        // Tickets are single use. Replacing the WebSocket revokes the
        // live datagram path even before its next sample arrives.
        assert!(client.connect(request(&origin)).await.is_err());
        let _ = attach(&relay, &phone);
        connection.closed().await;
        assert!(!relay.using_datagrams(ID));
    })
    .await
    .expect("loopback WebTransport handshake or observation stalled");
}

#[cfg(feature = "desktop")]
#[test]
fn setup_stills_are_requested_once_and_never_queued_as_observations() {
    let relay = Relay::default();
    let mut display = relay.native();
    let phone = Endpoint::Phone(ID.into());
    let (tx, mut rx) = attach(&relay, &phone);
    assert_eq!(json_packet(rx.try_recv().unwrap())["calibration"], 1);
    display.try_recv().unwrap();
    let profile =
        |lens: &str| text(json!({"type":"profile","lens":lens,"width":1280,"height":720}));
    relay.route(&phone, &tx, profile("back")).unwrap();
    let p = relay.profile(ID).unwrap();
    let shot = relay.still(ID, &p, 42).unwrap();
    assert_eq!(json_packet(rx.try_recv().unwrap())["request"], 42);
    let response = |request: u64| {
        text(
            json!({"type":"calibration","lens":"back","width":1280,"height":720,"request":request,"jpeg":"a".repeat(48000)}),
        )
    };
    relay.route(&phone, &tx, response(41)).unwrap();
    assert!(shot.try_recv().is_err());
    relay.route(&phone, &tx, response(42)).unwrap();
    assert_eq!(shot.try_recv().unwrap().unwrap().len(), 48000);
    relay.route(&phone, &tx, response(42)).unwrap();
    let stale = relay.still(ID, &p, 43).unwrap();
    relay.route(&phone, &tx, profile("front")).unwrap();
    assert!(stale.recv().is_err());
    assert!(relay.still(ID, &p, 44).is_err());
    assert!(display.is_empty());
    assert!(
        relay
            .route(
                &phone,
                &tx,
                text(json!({"type":"clock","sentAt":0,"padding":"a".repeat(33000)}))
            )
            .is_err()
    );
}
