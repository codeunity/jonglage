//! The LAN identity is independent from the short-lived invitation shown in the QR.
use crate::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rcgen::{CertificateParams, DnType, ExtendedKeyUsagePurpose, KeyPair};
use ring::hmac;
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    io::Write,
    net::Ipv4Addr,
    path::{Path, PathBuf},
};
use time::{Duration, OffsetDateTime};

pub fn home() -> PathBuf {
    env::var_os("JONGLAGE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            env::var_os("LOCALAPPDATA")
                .or_else(|| env::var_os("HOME"))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("recordings"))
                .join("Jonglage")
        })
}

pub fn save(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    let tmp = path.with_extension(format!("{}.new", std::process::id()));
    let mut file = fs::File::create(&tmp)?;
    serde_json::to_writer(&mut file, value)?;
    file.flush()?;
    drop(file);
    fs::rename(tmp, path)
}

#[derive(Serialize, Deserialize)]
pub struct Identity {
    key: [u8; 32],
    address: Ipv4Addr,
    expires: i64,
    pub cert: Vec<u8>,
    pub private: Vec<u8>,
}

impl Identity {
    pub fn last_address() -> Option<Ipv4Addr> {
        let bytes = fs::read(home().join("identity.json")).ok()?;
        serde_json::from_slice::<Self>(&bytes)
            .ok()
            .map(|id| id.address)
    }

    pub fn load(path: &Path, address: Ipv4Addr, forget: bool) -> Result<Self> {
        let now = OffsetDateTime::now_utc();
        let mut key = [0; 32];
        if !forget && path.try_exists()? {
            let old: Self = serde_json::from_slice(&fs::read(path)?)?;
            if old.address == address && old.expires > (now + Duration::days(1)).unix_timestamp() {
                return Ok(old);
            }
            key = old.key;
        } else {
            getrandom::fill(&mut key).map_err(|e| io::Error::other(e.to_string()))?;
        }
        let private = KeyPair::generate()?;
        let mut params = CertificateParams::new(vec![address.to_string()])?;
        params
            .distinguished_name
            .push(DnType::CommonName, address.to_string());
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.not_before = now - Duration::minutes(5);
        params.not_after = now + Duration::days(365);
        let expires = params.not_after.unix_timestamp();
        let cert = params.self_signed(&private)?;
        let identity = Self {
            key,
            address,
            expires,
            cert: cert.der().to_vec(),
            private: private.serialize_der(),
        };
        save(path, &identity)?;
        Ok(identity)
    }

    fn signing_key(&self) -> hmac::Key {
        hmac::Key::new(hmac::HMAC_SHA256, &self.key)
    }
    pub fn sign(&self, id: &str) -> String {
        URL_SAFE_NO_PAD.encode(hmac::sign(&self.signing_key(), id.as_bytes()).as_ref())
    }
    pub fn verify(&self, id: &str, tag: &str) -> bool {
        URL_SAFE_NO_PAD
            .decode(tag)
            .is_ok_and(|value| hmac::verify(&self.signing_key(), id.as_bytes(), &value).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_paired_phone_survives_restart() {
        let dir = env::temp_dir().join(format!("jonglage-id-test-{}", std::process::id()));
        let path = dir.join("identity.json");
        let ip = Ipv4Addr::LOCALHOST;
        let first = Identity::load(&path, ip, true).unwrap();
        let tag = first.sign("camera A");
        let next = Identity::load(&path, ip, false).unwrap();
        assert_eq!(first.cert, next.cert);
        assert!(next.verify("camera A", &tag));
        assert!(!next.verify("camera B", &tag));
        assert!(!next.verify("camera A", "bad"));
        let revoked = Identity::load(&path, ip, true).unwrap();
        assert!(!revoked.verify("camera A", &tag));
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
