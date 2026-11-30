//! Połączenie z serwerem synchronizacji.
//!
//! Klient ufa tylko serwerowi, którego klucz zgadza się z kodem parowania.
//! Nie ma opcji pomijania tego sprawdzenia. Funkcje czekają na odpowiedź,
//! więc trzeba je wywoływać poza wątkiem interfejsu.

pub mod agent;
mod tls;

use reqwest::blocking::{Body, Client as Http, RequestBuilder, Response};
use reqwest::redirect::Policy;
use reqwest::{Method, Url};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::Arc;
use std::time::Duration;
use titanium_sync::api::*;
use titanium_sync::protocol::{Blob, Changes, Op, OpResult, Remote, RemoteError, RemoteResult, Version};
use titanium_sync::Hash;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Czas na zwykłą odpowiedź, a przy pobieraniu na każdy kolejny fragment.
const TIMEOUT: Duration = Duration::from_secs(60);
/// Najwolniejsze wysyłanie, na jakie się zgadzamy (bajty na sekundę).
const MIN_UPLOAD_SPEED: u64 = 16 * 1024;
const CHUNK: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("brak połączenia z serwerem: {0}")]
    Offline(String),
    /// Pod tym adresem odpowiada serwer z innym kluczem.
    #[error("pod tym adresem działa inny serwer")]
    WrongServer,
    #[error("{1}")]
    Api(ErrorCode, String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<Error> for RemoteError {
    fn from(e: Error) -> Self {
        match e {
            Error::Offline(message) => Self::Offline(message),
            // Np. ten sam adres w innej sieci. Po powrocie do domu zadziała.
            Error::WrongServer => Self::Offline(e.to_string()),
            Error::Api(code, message) => match code {
                ErrorCode::HistoryMismatch => Self::HistoryMismatch,
                ErrorCode::BlobMismatch => Self::BlobMismatch,
                ErrorCode::BlobRejected => Self::BlobRejected(message),
                ErrorCode::Internal | ErrorCode::TooManyAttempts => Self::Offline(message),
                _ => Self::Refused(message),
            },
        }
    }
}

/// Sekret urządzenia. Serwer przy parowaniu dostaje tylko jego skrót.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    pub fn generate() -> io::Result<Self> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
        Ok(Self(bytes.iter().map(|b| format!("{b:02x}")).collect()))
    }

    /// Token zapisany wcześniej w bezpiecznym miejscu.
    pub fn from_saved(token: String) -> Self {
        Self(token)
    }

    /// Tylko do zapisania w bezpiecznym miejscu.
    pub fn secret(&self) -> &str {
        &self.0
    }

    pub fn hash(&self) -> Hash {
        Hash::of(self.0.as_bytes())
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(***)")
    }
}

#[derive(Clone)]
pub struct Client {
    http: Http,
    base: Url,
    token: Option<Token>,
    /// Ostatnie połączenie odrzucono z powodu klucza.
    wrong_key: Arc<AtomicBool>,
}

impl Client {
    pub fn new(address: &str, fingerprint: &Hash, token: Option<Token>) -> Result<Self> {
        let bad = |message: &str| Error::Api(ErrorCode::BadRequest, message.into());
        if !valid_address(address) {
            return Err(bad("niepoprawny adres serwera"));
        }
        let base = Url::parse(&format!("https://{address}/api/v1")).map_err(|_| bad("niepoprawny adres serwera"))?;
        let wrong_key = Arc::new(AtomicBool::new(false));
        let tls = tls::config(fingerprint.clone(), wrong_key.clone()).map_err(|e| bad(&e.to_string()))?;
        let http = Http::builder()
            .tls_backend_preconfigured(tls)
            .https_only(true)
            .no_proxy()
            // Przekierowanie mogłoby wysłać token gdzie indziej.
            .redirect(Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| Error::Offline(describe(&e)))?;
        Ok(Self { http, base, token, wrong_key })
    }

    /// Paruje urządzenie. `token` trzeba zapisać przed wywołaniem: po utracie
    /// odpowiedzi ten sam kod z tym samym tokenem można wysłać ponownie.
    pub fn pair(code: &PairingCode, token: &Token, device_name: &str) -> Result<(Self, Me)> {
        let client = Self::new(&code.address, &code.fingerprint, Some(token.clone()))?;
        let request = PairRequest {
            code_id: code.code_id.clone(),
            secret: code.secret.clone(),
            token_hash: token.hash(),
            device_name: device_name.into(),
        };
        let me = client.call(client.open(Method::POST, &["pair"]).json(&request))?;
        Ok((client, me))
    }

    pub fn info(&self) -> Result<Info> {
        let info: Info = self.call(self.open(Method::GET, &["info"]))?;
        if info.api != API_VERSION {
            return Err(Error::Api(ErrorCode::UnsupportedApi, "serwer ma inną wersję API".into()));
        }
        Ok(info)
    }

    pub fn me(&self) -> Result<Me> {
        self.get(&["me"])
    }

    pub fn vaults(&self) -> Result<Vec<VaultInfo>> {
        self.get(&["vaults"])
    }

    pub fn create_vault(&self, request: &CreateVault) -> Result<VaultInfo> {
        self.post(&["vaults"], request)
    }

    /// Czeka na sygnały o zmianach i dla każdego wywołuje `f(true)`, także
    /// zaraz po połączeniu. Co kilkanaście sekund ciszy wywołuje `f(false)`.
    /// Kończy, gdy `f` zwróci `false` albo serwer zamknie połączenie.
    pub fn watch(&self, vault: &str, f: &mut dyn FnMut(bool) -> bool) -> Result<()> {
        let response = self.send(self.request(Method::GET, &["vaults", vault, "events"]))?;
        for line in BufReader::new(response).lines() {
            let line = line.map_err(|e| Error::Offline(describe(&e)))?;
            let go_on = match line.as_str() {
                "data: changed" => f(true),
                line if line.starts_with(':') => f(false),
                _ => true,
            };
            if !go_on {
                break;
            }
        }
        Ok(())
    }

    // --- Panel administratora ---

    pub fn overview(&self) -> Result<Overview> {
        self.get(&["admin", "overview"])
    }

    pub fn devices(&self) -> Result<Vec<DeviceInfo>> {
        self.get(&["admin", "devices"])
    }

    pub fn update_device(&self, id: &str, change: &UpdateDevice) -> Result<DeviceInfo> {
        self.post(&["admin", "devices", id], change)
    }

    pub fn revoke_device(&self, id: &str) -> Result<()> {
        self.call(self.request(Method::DELETE, &["admin", "devices", id]))
    }

    pub fn create_pairing(&self, request: &CreatePairing) -> Result<Pairing> {
        self.post(&["admin", "pairings"], request)
    }

    pub fn history(&self, vault: &str, query: &HistoryQuery) -> Result<Vec<HistoryItem>> {
        self.call(self.request(Method::GET, &["admin", "vaults", vault, "history"]).query(query))
    }

    pub fn restore(&self, vault: &str, request: &RestoreRequest) -> Result<OpResult> {
        self.post(&["admin", "vaults", vault, "restore"], request)
    }

    pub fn events(&self, query: &EventsQuery) -> Result<Vec<EventInfo>> {
        self.call(self.request(Method::GET, &["admin", "events"]).query(query))
    }

    // --- Wspólne ---

    /// Żądanie bez tokenu.
    fn open(&self, method: Method, path: &[&str]) -> RequestBuilder {
        let mut url = self.base.clone();
        // Adres https zawsze ma ścieżkę. Segmenty są kodowane, więc
        // identyfikator nie zmieni adresu żądania.
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.extend(path);
        }
        self.http.request(method, url)
    }

    fn request(&self, method: Method, path: &[&str]) -> RequestBuilder {
        let request = self.open(method, path);
        match &self.token {
            Some(token) => request.bearer_auth(token.secret()),
            None => request,
        }
    }

    fn get<T: DeserializeOwned>(&self, path: &[&str]) -> Result<T> {
        self.call(self.request(Method::GET, path))
    }

    fn post<T: DeserializeOwned>(&self, path: &[&str], body: &impl Serialize) -> Result<T> {
        self.call(self.request(Method::POST, path).json(body))
    }

    fn call<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T> {
        self.send(request)?.json().map_err(|e| Error::Offline(describe(&e)))
    }

    fn send(&self, request: RequestBuilder) -> Result<Response> {
        self.wrong_key.store(false, Ordering::SeqCst);
        let response = request.send().map_err(|e| match self.wrong_key.load(Ordering::SeqCst) {
            true => Error::WrongServer,
            false => Error::Offline(describe(&e)),
        })?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        Err(match response.json::<ErrorBody>() {
            Ok(body) => Error::Api(body.error, body.message),
            Err(_) if status.is_server_error() => Error::Offline(format!("odpowiedź HTTP {status}")),
            Err(_) => Error::Api(ErrorCode::Unknown, format!("odpowiedź HTTP {status}")),
        })
    }
}

/// Opis błędu razem z przyczyną, której `reqwest` nie pokazuje.
fn describe(e: &dyn std::error::Error) -> String {
    let mut e = e;
    while let Some(source) = e.source() {
        e = source;
    }
    e.to_string()
}

/// Serwer dla silnika synchronizacji, dla jednego vaulta.
pub struct HttpRemote {
    client: Client,
    vault: String,
    max_blob: Option<u64>,
}

impl HttpRemote {
    pub fn new(client: Client, vault_id: &str) -> Self {
        Self { client, vault: vault_id.into(), max_blob: None }
    }

    fn request(&self, method: Method, path: &[&str]) -> RequestBuilder {
        self.client.request(method, &[&["vaults", self.vault.as_str()], path].concat())
    }
}

impl Remote for HttpRemote {
    fn changes(&mut self, cursor: &Version, tip: &Version) -> RemoteResult<Changes> {
        let query = ChangesQuery {
            cursor_seq: cursor.seq,
            cursor_chain: cursor.chain.clone(),
            tip_seq: tip.seq,
            tip_chain: tip.chain.clone(),
        };
        Ok(self.client.call(self.request(Method::GET, &["changes"]).query(&query))?)
    }

    fn missing_blobs(&mut self, blobs: &[Blob]) -> RemoteResult<Vec<Hash>> {
        let mut missing = Vec::new();
        for blobs in blobs.chunks(MAX_ITEMS) {
            let request = MissingRequest { blobs: blobs.to_vec() };
            let response: MissingResponse =
                self.client.call(self.request(Method::POST, &["blobs", "missing"]).json(&request))?;
            missing.extend(response.missing);
        }
        Ok(missing)
    }

    fn put_blob(&mut self, blob: &Blob, content: &mut dyn Read) -> RemoteResult<()> {
        // Serwer odrzuca za duże pliki, ale lepiej w ogóle ich nie wysyłać.
        let max = match self.max_blob {
            Some(max) => max,
            None => *self.max_blob.insert(self.client.info()?.max_blob),
        };
        if blob.size > max {
            return Err(RemoteError::BlobRejected(format!("plik jest większy niż {} MB", max / 1024 / 1024)));
        }
        // `reqwest` wymaga treści `'static`, a `content` jest pożyczona.
        // Dlatego żądanie działa w osobnym wątku i dostaje ją w kawałkach.
        let (send, chunks) = sync_channel(2);
        let request = self
            .request(Method::PUT, &["blobs", blob.hash.as_str()])
            .query(&UploadQuery { size: blob.size })
            .timeout(TIMEOUT + Duration::from_secs(blob.size / MIN_UPLOAD_SPEED))
            .body(Body::sized(Chunks { chunks, current: Vec::new(), used: 0 }, blob.size));
        let client = &self.client;
        std::thread::scope(|scope| {
            let sending = scope.spawn(move || client.call::<()>(request));
            let mut read = 0u64;
            let mut broken = false;
            loop {
                let mut chunk = vec![0; CHUNK];
                let n = match content.read(&mut chunk) {
                    Ok(n) => n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => {
                        broken = true;
                        0
                    }
                };
                read += n as u64;
                broken |= read > blob.size || (n == 0 && read < blob.size);
                if broken {
                    let _ = send.send(Err(io::Error::other("plik zmienił się w trakcie wysyłania")));
                    break;
                }
                chunk.truncate(n);
                // Błąd = żądanie już się skończyło, wynik poda wątek.
                if n == 0 || send.send(Ok(chunk)).is_err() {
                    break;
                }
            }
            drop(send);
            let result = sending.join().unwrap_or_else(|_| Err(Error::Offline("wysyłanie przerwane".into())));
            match broken {
                true => Err(RemoteError::BlobMismatch),
                false => Ok(result?),
            }
        })
    }

    fn get_blob(&mut self, hash: &Hash, out: &mut dyn Write) -> RemoteResult<()> {
        let response = self.client.send(self.request(Method::GET, &["blobs", hash.as_str()]));
        let mut response = response.map_err(|e| match e {
            Error::Api(ErrorCode::BlobNotFound, _) => RemoteError::BlobNotFound(hash.clone()),
            e => e.into(),
        })?;
        io::copy(&mut response, out).map_err(|e| RemoteError::Offline(describe(&e)))?;
        Ok(())
    }

    fn push(&mut self, tip: &Version, ops: &[Op]) -> RemoteResult<Vec<OpResult>> {
        let request = PushRequest { tip: tip.clone(), ops: ops.to_vec() };
        let response: PushResponse = self.client.call(self.request(Method::POST, &["ops"]).json(&request))?;
        Ok(response.results)
    }
}

/// Treść żądania odbierana w kawałkach z innego wątku.
struct Chunks {
    chunks: Receiver<io::Result<Vec<u8>>>,
    current: Vec<u8>,
    used: usize,
}

impl Read for Chunks {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.used == self.current.len() {
            match self.chunks.recv() {
                Ok(chunk) => (self.current, self.used) = (chunk?, 0),
                Err(_) => return Ok(0),
            }
        }
        let n = buf.len().min(self.current.len() - self.used);
        buf[..n].copy_from_slice(&self.current[self.used..self.used + n]);
        self.used += n;
        Ok(n)
    }
}
