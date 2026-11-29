//! Klucz serwera i szyfrowanie (tylko TLS 1.3).
//!
//! Urządzenia rozpoznają serwer po kluczu z kodu parowania, a nie po domenie.
//! Certyfikat jest tylko opakowaniem i powstaje przy każdym starcie.

use crate::error::{Error, Result};
use crate::storage::{create_dirs, sync_dir};
use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use titanium_sync::Hash;
use tokio_rustls::rustls::crypto::ring;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use tokio_rustls::rustls::server::ParsedCertificate;
use tokio_rustls::rustls::version::TLS13;
use tokio_rustls::rustls::{ClientConfig, ClientConnection, RootCertStore, ServerConfig, StreamOwned};

const KEY: &str = "tls/key.pem";
const NAME: &str = "titanium-server";
const CHECK_TIMEOUT: Duration = Duration::from_secs(5);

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

/// Klucz i nowy certyfikat dla niego.
fn certificate(state: &Path) -> Result<(KeyPair, CertificateDer<'static>)> {
    let pem = fs::read_to_string(state.join(KEY)).map_err(internal)?;
    let key = KeyPair::from_pem(&pem).map_err(internal)?;
    let params = CertificateParams::new(vec![NAME.into()]).map_err(internal)?;
    let cert = params.self_signed(&key).map_err(internal)?;
    Ok((key, cert.der().clone()))
}

/// Konfiguracja TLS i odcisk klucza, który trafia do kodu parowania.
pub fn load(state: &Path) -> Result<(Arc<ServerConfig>, Hash)> {
    let (key, cert) = certificate(state)?;
    let public = ParsedCertificate::try_from(&cert).map_err(internal)?.subject_public_key_info();
    let config = ServerConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_protocol_versions(&[&TLS13])
        .map_err(internal)?
        .with_no_client_auth()
        .with_single_cert(
            vec![cert],
            PrivateKeyDer::try_from(key.serialize_der()).map_err(internal)?,
        )
        .map_err(internal)?;
    Ok((Arc::new(config), Hash::of(&public)))
}

/// Pyta działający serwer, czy jest sprawny (polecenie `health`).
///
/// Klucz sprawdzamy jak każde urządzenie, tylko wzorem jest certyfikat
/// z tego samego klucza, a nie odcisk z kodu parowania.
pub fn check_health(state: &Path, address: SocketAddr) -> Result<()> {
    let failed = |e: &dyn std::fmt::Display| Error::Internal(format!("serwer nie odpowiada poprawnie: {e}"));
    let mut roots = RootCertStore::empty();
    roots.add(certificate(state)?.1).map_err(internal)?;
    let config = ClientConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_protocol_versions(&[&TLS13])
        .map_err(internal)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from(NAME).map_err(internal)?;
    let connection = ClientConnection::new(Arc::new(config), name).map_err(internal)?;
    let tcp = TcpStream::connect_timeout(&address, CHECK_TIMEOUT).map_err(|e| failed(&e))?;
    tcp.set_read_timeout(Some(CHECK_TIMEOUT))?;
    tcp.set_write_timeout(Some(CHECK_TIMEOUT))?;
    let mut stream = StreamOwned::new(connection, tcp);
    let request = format!("GET /api/v1/health HTTP/1.1\r\nHost: {NAME}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).map_err(|e| failed(&e))?;
    let mut status = [0; 12];
    stream.read_exact(&mut status).map_err(|e| failed(&e))?;
    match &status {
        b"HTTP/1.1 200" => Ok(()),
        other => Err(failed(&String::from_utf8_lossy(other))),
    }
}
