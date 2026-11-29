//! Klucz serwera i szyfrowanie (tylko TLS 1.3).
//!
//! Urządzenia rozpoznają serwer po kluczu z kodu parowania, a nie po domenie.
//! Certyfikat jest tylko opakowaniem i powstaje przy każdym starcie.

use crate::error::{Error, Result};
use crate::storage::{create_dirs, sync_dir};
use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;
use titanium_sync::Hash;
use tokio_rustls::rustls::crypto::ring;
use tokio_rustls::rustls::pki_types::PrivateKeyDer;
use tokio_rustls::rustls::server::ParsedCertificate;
use tokio_rustls::rustls::version::TLS13;
use tokio_rustls::rustls::ServerConfig;

const KEY: &str = "tls/key.pem";

fn internal(e: impl std::fmt::Display) -> Error {
    Error::Internal(format!("klucz TLS: {e}"))
}

/// Tworzy klucz, jeśli go nie ma. Istniejącego nigdy nie zmienia, bo
/// wszystkie urządzenia przestałyby ufać serwerowi.
pub fn ensure_key(state: &Path) -> Result<()> {
    if state.join(KEY).try_exists()? {
        return Ok(());
    }
    let dir = create_dirs(state, Path::new("tls"))?;
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).map_err(internal)?;
    let tmp = dir.join("key.tmp");
    let _ = fs::remove_file(&tmp);
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    file.write_all(key.serialize_pem().as_bytes())?;
    file.sync_all()?;
    fs::rename(&tmp, state.join(KEY))?;
    Ok(sync_dir(&dir)?)
}

/// Konfiguracja TLS i odcisk klucza, który trafia do kodu parowania.
pub fn load(state: &Path) -> Result<(Arc<ServerConfig>, Hash)> {
    let pem = fs::read_to_string(state.join(KEY)).map_err(internal)?;
    let key = KeyPair::from_pem(&pem).map_err(internal)?;
    let params = CertificateParams::new(vec!["titanium-server".into()]).map_err(internal)?;
    let cert = params.self_signed(&key).map_err(internal)?;
    let public = ParsedCertificate::try_from(cert.der()).map_err(internal)?.subject_public_key_info();
    let config = ServerConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_protocol_versions(&[&TLS13])
        .map_err(internal)?
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.der().clone()],
            PrivateKeyDer::try_from(key.serialize_der()).map_err(internal)?,
        )
        .map_err(internal)?;
    Ok((Arc::new(config), Hash::of(&public)))
}
