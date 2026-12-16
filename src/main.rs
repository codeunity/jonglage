mod packets;
mod relay;
mod site;

use axum_server::{
    accept::NoDelayAcceptor,
    tls_rustls::{RustlsConfig, from_tcp_rustls},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use qrcode::{QrCode, render::svg};
use rcgen::{CertificateParams, DnType, ExtendedKeyUsagePurpose, KeyPair};
use std::{
    env, io,
    net::{IpAddr, Ipv4Addr, SocketAddrV4, TcpListener},
};
use time::{Duration, OffsetDateTime};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn configured_port(name: &str, default: u16) -> Result<u16> {
    let value = match env::var(name) {
        Ok(s) if !s.is_empty() => s.parse()?,
        _ => default,
    };
    if value == 0 {
        return Err(format!("{name} must be a nonzero port").into());
    }
    Ok(value)
}

fn phone_address() -> io::Result<Option<Ipv4Addr>> {
    let override_ip = env::var("LAN_IP").ok().filter(|s| !s.is_empty());
    let mut ethernet = None;
    for interface in if_addrs::get_if_addrs()? {
        let IpAddr::V4(ip) = interface.ip() else {
            continue;
        };
        if ip.is_loopback() || !interface.is_oper_up() {
            continue;
        }
        if let Some(chosen) = &override_ip {
            if &ip.to_string() == chosen {
                return Ok(Some(ip));
            }
            continue;
        }
        let name = interface.name.to_ascii_lowercase();
        let virtual_names = [
            "vpn",
            "virtual",
            "vethernet",
            "docker",
            "tailscale",
            "wsl",
            "tunnel",
            "vmware",
        ];
        if !ip.is_private() || interface.is_p2p() || virtual_names.iter().any(|s| name.contains(s))
        {
            continue;
        }
        if ["wifi", "wi-fi", "wlan", "wireless"]
            .iter()
            .any(|s| name.contains(s))
        {
            return Ok(Some(ip));
        }
        ethernet.get_or_insert(ip);
    }
    Ok(ethernet)
}

// Keep both the ephemeral HTTPS key and pairing secret in memory only.
async fn start_phone(state: &mut site::State, port: u16) -> Result<()> {
    let address = phone_address()?.ok_or("Join the same LAN and restart, or set LAN_IP.")?;
    let host = SocketAddrV4::new(address, port);
    let listener = TcpListener::bind(host)?;
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::new(vec![address.to_string()])?;
    params
        .distinguished_name
        .push(DnType::CommonName, address.to_string());
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let now = OffsetDateTime::now_utc();
    params.not_before = now - Duration::minutes(5);
    params.not_after = now + Duration::days(30);
    let cert = params.self_signed(&key)?;
    let config = RustlsConfig::from_der(vec![cert.der().to_vec()], key.serialize_der()).await?;
    let server = from_tcp_rustls(listener, config)?.map(|tls| tls.acceptor(NoDelayAcceptor::new()));
    let url = format!("https://{host}/phone.html#{}", state.pairing.token);
    let qr = QrCode::new(&url)?
        .render::<svg::Color>()
        .module_dimensions(8, 8)
        .build();
    let phones = state.for_phone(host);
    state.pairing.url = Some(url);
    state.pairing.qr = Some(format!("data:image/svg+xml;base64,{}", STANDARD.encode(qr)));
    tokio::spawn(async move {
        if let Err(e) = server.serve(site::router(phones).into_make_service()).await {
            eprintln!("Phone connection stopped. {e}");
        }
    });
    println!("Phone camera on {host}. Scan the laptop QR code on the same network.");
    Ok(())
}

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let port = configured_port("PORT", 4173)?;
    let phone_port = configured_port("PHONE_PORT", port.saturating_add(1))?;
    let laptop = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let mut secret = [0; 24];
    getrandom::fill(&mut secret).map_err(|e| io::Error::other(e.to_string()))?;
    let mut state = site::State::laptop(port, URL_SAFE_NO_PAD.encode(secret))?;
    if let Err(err) = start_phone(&mut state, phone_port).await {
        eprintln!("Phone unavailable. {err}");
    }
    println!("Jonglage at http://localhost:{port}/");
    axum_server::from_tcp(laptop)?
        .acceptor(NoDelayAcceptor::new())
        .serve(site::router(state).into_make_service())
        .await?;
    Ok(())
}
