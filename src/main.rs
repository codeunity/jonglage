#[cfg(feature = "desktop")]
mod audit;
#[cfg(feature = "desktop")]
mod calibration;
#[cfg(feature = "desktop")]
mod capture;
#[cfg(feature = "desktop")]
mod desktop;
#[cfg(feature = "desktop")]
mod game;
mod identity;
#[cfg(feature = "desktop")]
mod learning;
mod packets;
#[cfg(feature = "desktop")]
mod quick;
#[cfg(feature = "desktop")]
mod record;
mod relay;
#[cfg(feature = "desktop")]
mod replay;
mod site;
#[cfg(feature = "desktop")]
mod sound;

use axum_server::{
    accept::NoDelayAcceptor,
    tls_rustls::{RustlsConfig, from_tcp_rustls},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use qrcode::{QrCode, render::svg};
use std::{
    env, io,
    net::{IpAddr, Ipv4Addr, SocketAddrV4, TcpListener},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// Standard hybrid GPU hints for this process. Windows per-app overrides
// still work, including on laptops with only an integrated adapter.
#[cfg(all(windows, feature = "desktop"))]
#[unsafe(no_mangle)]
pub static NvOptimusEnablement: u32 = 1;
#[cfg(all(windows, feature = "desktop"))]
#[unsafe(no_mangle)]
pub static AmdPowerXpressRequestHighPerformance: u32 = 1;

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
    let previous = identity::Identity::last_address();
    let mut wireless = None;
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
        // A laptop may have both a dock and Wi-Fi on the same subnet.
        // Prefer the bookmarked address while that adapter is still up.
        if Some(ip) == previous {
            return Ok(Some(ip));
        }
        if ["wifi", "wi-fi", "wlan", "wireless"]
            .iter()
            .any(|s| name.contains(s))
        {
            wireless.get_or_insert(ip);
        }
        ethernet.get_or_insert(ip);
    }
    Ok(wireless.or(ethernet))
}

async fn start_phone(state: &mut site::State, port: u16, forget: bool) -> Result<()> {
    let address = phone_address()?.ok_or("Join the same LAN and restart, or set LAN_IP.")?;
    let host = SocketAddrV4::new(address, port);
    let listener = TcpListener::bind(host)?;
    let identity = std::sync::Arc::new(identity::Identity::load(
        &identity::home().join("identity.json"),
        address,
        forget,
    )?);
    let config =
        RustlsConfig::from_der(vec![identity.cert.clone()], identity.private.clone()).await?;
    state.identity = Some(identity);
    let server = from_tcp_rustls(listener, config)?.map(|tls| tls.acceptor(NoDelayAcceptor::new()));
    let url = format!("https://{host}/phone.html#{}", state.pairing.token);
    let qr = QrCode::new(&url)?
        .render::<svg::Color>()
        .module_dimensions(8, 8)
        .build();
    if let Err(e) = state.relay.start_datagrams(host) {
        eprintln!("Using WebSocket only ({e})");
    }
    let phones = state.for_phone(host);
    state.pairing.url = Some(url);
    state.pairing.qr = Some(format!("data:image/svg+xml;base64,{}", STANDARD.encode(qr)));
    tokio::spawn(async move {
        let service =
            site::router(phones).into_make_service_with_connect_info::<std::net::SocketAddr>();
        if let Err(e) = server.serve(service).await {
            eprintln!("Phone connection stopped. {e}");
        }
    });
    println!("Phone camera on {host}. Scan the laptop QR code on the same network.");
    Ok(())
}

#[cfg(all(windows, feature = "desktop"))]
fn find_desktop_assets() -> io::Result<()> {
    // Windows may launch a pin with the executable directory as its
    // working directory. Find the matching assets for either build path.
    if !std::path::Path::new("public/phone.html").is_file() {
        let exe = env::current_exe()?;
        if let Some(root) = exe
            .ancestors()
            .skip(1)
            .take(4)
            .find(|p| p.join("public/phone.html").is_file() && p.join("Jonglage.cmd").is_file())
        {
            env::set_current_dir(root)?;
        }
    }
    Ok(())
}

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    #[cfg(feature = "desktop")]
    if let Some(path) = env::args_os()
        .skip_while(|a| a != "--learning-check")
        .nth(1)
    {
        return learning::check(std::path::Path::new(&path));
    }
    #[cfg(feature = "desktop")]
    if let Some(path) = env::args_os()
        .skip_while(|a| a != "--learning-export")
        .nth(1)
    {
        let model = env::args_os()
            .skip_while(|a| a != "--model")
            .nth(1)
            .map(std::path::PathBuf::from);
        return audit::export(std::path::Path::new(&path), model.as_deref());
    }
    #[cfg(feature = "desktop")]
    if env::args().any(|a| a == "--gpu-info") {
        return desktop::gpu_info();
    }
    let port = configured_port("PORT", 4173)?;
    let phone_port = configured_port("PHONE_PORT", port.saturating_add(1))?;
    let web = !cfg!(feature = "desktop") || env::args().any(|a| a == "--web");
    #[cfg(feature = "desktop")]
    if let Some(path) = env::args_os().skip_while(|a| a != "--fusion").nth(1) {
        return replay::fusion_report(&std::path::PathBuf::from(path));
    }
    #[cfg(feature = "desktop")]
    if let Some(path) = env::args_os().skip_while(|a| a != "--shadow").nth(1) {
        return replay::shadow_report(&std::path::PathBuf::from(path));
    }
    #[cfg(feature = "desktop")]
    if let Some(path) = env::args_os().skip_while(|a| a != "--audit").nth(1) {
        return audit::run(&std::path::PathBuf::from(path));
    }
    #[cfg(feature = "desktop")]
    if let Some(path) = env::args_os().skip_while(|a| a != "--analyze").nth(1) {
        return game::analyze(&std::path::PathBuf::from(path));
    }
    #[cfg(all(windows, feature = "desktop"))]
    if !web {
        find_desktop_assets()?;
    }
    let laptop = web
        .then(|| TcpListener::bind((Ipv4Addr::LOCALHOST, port)))
        .transpose()?;
    let mut secret = [0; 24];
    getrandom::fill(&mut secret).map_err(|e| io::Error::other(e.to_string()))?;
    let mut state = site::State::laptop(port, URL_SAFE_NO_PAD.encode(secret))?;
    #[cfg(feature = "desktop")]
    let native = (!web).then(|| state.relay.native());
    let forget = env::args().any(|a| a == "--forget-phones");
    let error = start_phone(&mut state, phone_port, forget)
        .await
        .err()
        .map(|e| format!("Phone port {phone_port} unavailable. {e}"));
    if let Some(err) = &error {
        eprintln!("{err}");
        if forget {
            return Err(err.clone().into());
        }
    }
    #[cfg(feature = "desktop")]
    if let Some(rx) = native {
        #[cfg(windows)]
        if env::args().any(|a| a == "--launcher") {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn FreeConsole() -> i32;
            }
            // SAFETY: detach only the GUI from its launcher after the
            // phone startup messages have finished using the console.
            unsafe { FreeConsole() };
        }
        return desktop::run(state, rx, error);
    }
    println!("Jonglage at http://localhost:{port}/");
    axum_server::from_tcp(laptop.unwrap())?
        .acceptor(NoDelayAcceptor::new())
        .serve(site::router(state).into_make_service())
        .await?;
    Ok(())
}
