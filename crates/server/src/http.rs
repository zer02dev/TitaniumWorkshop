//! API serwera (`/api/v1`) przez HTTPS.

use crate::backup;
use crate::db::{now_ms, Db};
use crate::error::{Error, Result};
use crate::mirror;
use crate::storage::{blocking, disk_space, Storage};
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Path as UrlPath, Query, Request, State};
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, Uri};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use futures_util::{stream, Stream, StreamExt};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use serde::de::DeserializeOwned;
use std::convert::Infallible;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use titanium_sync::api::*;
use titanium_sync::protocol::{Blob, Changes, OpResult, Version};
use titanium_sync::Hash;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, watch, Semaphore};
use tokio::time::timeout;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::TlsAcceptor;
use tokio_util::io::ReaderStream;

/// Pełna paczka operacji z najdłuższymi ścieżkami to mniej niż 1 MiB.
const MAX_JSON: usize = 2 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 256;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const HEADER_TIMEOUT: Duration = Duration::from_secs(30);
const BODY_TIMEOUT: Duration = Duration::from_secs(30);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);
/// Co ile otwarty podgląd zmian sprawdza, czy urządzenie nadal ma dostęp.
const ACCESS_CHECK: Duration = Duration::from_secs(30);
/// Nieudane próby parowania na minutę, łącznie ze wszystkich adresów
/// (Docker może ukrywać adres urządzenia).
const MAX_PAIR_FAILURES: u32 = 30;
/// Tyle musi zostać wolne na dysku z bazą.
const STATE_RESERVE: u64 = 500 * 1024 * 1024;
const MAX_HOST_STATUS: u64 = 64 * 1024;
const HOST_STATUS_AGE_MS: i64 = 30 * 60 * 1000;
const MIRROR_EVERY: Duration = Duration::from_secs(60);
const EXPORT_EVERY: Duration = Duration::from_secs(60 * 60);
const EXPORT_RETRY: Duration = Duration::from_secs(10 * 60);

pub struct App {
    pub db: Db,
    pub storage: Storage,
    state: PathBuf,
    host_status: Option<PathBuf>,
    started_ms: i64,
    /// Zmieniony vault albo `None`, gdy zmieniły się uprawnienia.
    changed: broadcast::Sender<Option<String>>,
    /// Budzi odświeżanie czytelnej kopii.
    mirror: mpsc::SyncSender<()>,
    mirror_errors: Mutex<Vec<String>>,
    pair_failures: Mutex<(Instant, u32)>,
    stopping: watch::Sender<bool>,
}

type AppState = State<Arc<App>>;

impl App {
    /// Uruchamia też odświeżanie czytelnej kopii i eksport bazy w tle.
    /// Oba można bezpiecznie przerwać w każdej chwili.
    pub fn start(db: Db, storage: Storage, state: PathBuf, host_status: Option<PathBuf>) -> Arc<Self> {
        let (mirror, wake) = mpsc::sync_channel(1);
        let app = Arc::new(Self {
            db,
            storage,
            state,
            host_status,
            started_ms: now_ms(),
            changed: broadcast::channel(64).0,
            mirror,
            mirror_errors: Mutex::default(),
            pair_failures: Mutex::new((Instant::now(), 0)),
            stopping: watch::channel(false).0,
        });
        let background = app.clone();
        std::thread::spawn(move || loop {
            background.refresh_mirror();
            // Ponawiamy także bez zmian, bo mogła minąć przyczyna błędu.
            if let Err(mpsc::RecvTimeoutError::Disconnected) = wake.recv_timeout(MIRROR_EVERY) {
                return;
            }
        });
        let background = app.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(background.export());
        });
        app
    }

    fn refresh_mirror(&self) {
        let problems = self.db.vault_ids().map(|vaults| {
            let refresh = |v: &String| mirror::refresh(&self.db, &self.storage, v).unwrap_or_else(|e| vec![format!("{v}: {e}")]);
            vaults.iter().flat_map(refresh).collect()
        });
        let problems: Vec<String> = problems.unwrap_or_else(|e| vec![e.to_string()]);
        let mut known = self.mirror_errors.lock().unwrap_or_else(PoisonError::into_inner);
        for problem in problems.iter().filter(|p| !known.contains(p)) {
            eprintln!("czytelna kopia: {problem}");
        }
        *known = problems;
    }

    /// Eksportuje bazę i zwraca, kiedy zrobić to znowu.
    fn export(&self) -> Duration {
        let result = backup::export(&self.state, &self.storage);
        let error = result.as_ref().err().map(ToString::to_string).unwrap_or_default();
        let saved = self.db.set_meta("export_error", &error).and_then(|()| match result {
            Ok(()) => self.db.set_meta("export_ms", &now_ms().to_string()),
            Err(_) => Ok(()),
        });
        if let Err(e) = saved {
            eprintln!("eksport bazy: {e}");
        }
        if error.is_empty() {
            return EXPORT_EVERY;
        }
        eprintln!("eksport bazy: {error}");
        EXPORT_RETRY
    }

    fn vault_changed(&self, vault: &str) {
        // Pełna kolejka oznacza, że odświeżanie i tak już czeka.
        let _ = self.mirror.try_send(());
        let _ = self.changed.send(Some(vault.into()));
    }

    fn access_changed(&self) {
        let _ = self.changed.send(None);
    }

    fn check_state_space(&self) -> Result<()> {
        match disk_space(&self.state) {
            Some(space) if space.free >= STATE_RESERVE => Ok(()),
            _ => Err(Error::no_space()),
        }
    }

    fn overview(&self) -> Result<Overview> {
        Ok(Overview {
            version: env!("CARGO_PKG_VERSION").into(),
            started_ms: self.started_ms,
            now_ms: now_ms(),
            data_disk: disk_space(&self.storage.data),
            state_disk: disk_space(&self.state),
            reserve: self.storage.reserve,
            export_ms: self.db.meta("export_ms")?.and_then(|t| t.parse().ok()),
            export_error: self.db.meta("export_error")?.filter(|e| !e.is_empty()),
            mirror_errors: self.mirror_errors.lock().unwrap_or_else(PoisonError::into_inner).clone(),
            host: self.host_status.as_deref().and_then(|p| host_status(p, now_ms())),
        })
    }
}

/// Stan komputera zapisany przez skrypt systemowy. Wszystko, co wątpliwe
/// (brak, stary albo uszkodzony plik), oznacza „nieznane”.
fn host_status(path: &Path, now: i64) -> Option<serde_json::Value> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_HOST_STATUS {
        return None;
    }
    let status: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let age = now.checked_sub(status.get("time_ms")?.as_i64()?)?;
    (0..=HOST_STATUS_AGE_MS).contains(&age).then_some(status)
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        use ErrorCode::*;
        let code = self.code();
        let status = match code {
            Unauthorized => StatusCode::UNAUTHORIZED,
            Forbidden | InvalidCode => StatusCode::FORBIDDEN,
            NotFound | BlobNotFound | UnsupportedApi => StatusCode::NOT_FOUND,
            HistoryMismatch | LastAdmin => StatusCode::CONFLICT,
            BlobMismatch => StatusCode::UNPROCESSABLE_ENTITY,
            BlobRejected => StatusCode::PAYLOAD_TOO_LARGE,
            TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
            NoSpace => StatusCode::INSUFFICIENT_STORAGE,
            BadRequest => StatusCode::BAD_REQUEST,
            Internal | Unknown => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let message = match self {
            Error::Api(_, message) => message,
            Error::Internal(detail) => {
                eprintln!("błąd: {detail}");
                "błąd serwera".into()
            }
        };
        (status, Json(ErrorBody { error: code, message })).into_response()
    }
}

// --- Odczyt żądań ---

/// Urządzenie rozpoznane po tokenie.
struct Device(Me);

impl FromRequestParts<Arc<App>> for Device {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok()?.strip_prefix("Bearer "))
            .map(|t| Hash::of(t.as_bytes()))
            .ok_or_else(|| Error::api(ErrorCode::Unauthorized, "brak tokenu"))?;
        let app = app.clone();
        Ok(Self(blocking(move || app.db.authenticate(&token, now_ms())).await?))
    }
}

/// JSON, na który nie czekamy w nieskończoność.
struct JsonBody<T>(T);

impl<T: DeserializeOwned> FromRequest<Arc<App>> for JsonBody<T> {
    type Rejection = Error;

    async fn from_request(request: Request, app: &Arc<App>) -> Result<Self> {
        match timeout(BODY_TIMEOUT, Json::from_request(request, app)).await {
            Ok(Ok(Json(value))) => Ok(Self(value)),
            // Szczegóły błędu mogłyby zawierać fragment żądania.
            _ => Err(Error::bad("niepoprawne dane w żądaniu")),
        }
    }
}

struct Params<T>(T);

impl<T: DeserializeOwned> FromRequestParts<Arc<App>> for Params<T> {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _: &Arc<App>) -> Result<Self> {
        match Query::try_from_uri(&parts.uri) {
            Ok(Query(value)) => Ok(Self(value)),
            Err(_) => Err(Error::bad("niepoprawne parametry")),
        }
    }
}

type Reply<T> = Result<Json<T>>;

/// Wykonuje operację na bazie poza wątkami sieci.
async fn run<T: Send + 'static>(app: Arc<App>, f: impl FnOnce(&App) -> Result<T> + Send + 'static) -> Reply<T> {
    blocking(move || f(&app)).await.map(Json)
}

// --- Synchronizacja ---

async fn info(State(app): AppState) -> Json<Info> {
    Json(Info { api: API_VERSION, version: env!("CARGO_PKG_VERSION").into(), max_blob: app.storage.max_blob })
}

/// Czy działa baza i czy podłączony jest właściwy dysk z danymi.
async fn health(State(app): AppState) -> Reply<()> {
    run(app, |app| app.storage.check_instance(&app.db)).await
}

async fn pair(State(app): AppState, JsonBody(request): JsonBody<PairRequest>) -> Reply<Me> {
    run(app, move |app| {
        {
            let mut failures = app.pair_failures.lock().unwrap_or_else(PoisonError::into_inner);
            if failures.0.elapsed() > Duration::from_secs(60) {
                *failures = (Instant::now(), 0);
            }
            if failures.1 >= MAX_PAIR_FAILURES {
                return Err(Error::api(ErrorCode::TooManyAttempts, "za dużo prób: spróbuj za minutę"));
            }
            // Liczymy z góry, żeby równoległe próby nie ominęły limitu.
            failures.1 += 1;
        }
        let result = app.db.pair(&request, now_ms());
        if !matches!(&result, Err(e) if e.code() == ErrorCode::InvalidCode) {
            let mut failures = app.pair_failures.lock().unwrap_or_else(PoisonError::into_inner);
            failures.1 = failures.1.saturating_sub(1);
        }
        result
    })
    .await
}

async fn me(Device(me): Device) -> Json<Me> {
    Json(me)
}

async fn vaults(State(app): AppState, Device(me): Device) -> Reply<Vec<VaultInfo>> {
    run(app, move |app| app.db.vaults(&me.device_id)).await
}

async fn create_vault(
    State(app): AppState,
    Device(me): Device,
    JsonBody(request): JsonBody<CreateVault>,
) -> Reply<VaultInfo> {
    run(app, move |app| app.db.create_vault(&me.device_id, &request, now_ms())).await
}

async fn changes(
    State(app): AppState,
    Device(me): Device,
    UrlPath(vault): UrlPath<String>,
    Params(q): Params<ChangesQuery>,
) -> Reply<Changes> {
    let cursor = Version { seq: q.cursor_seq, chain: q.cursor_chain };
    let tip = Version { seq: q.tip_seq, chain: q.tip_chain };
    run(app, move |app| app.db.changes(&me.device_id, &vault, &cursor, &tip)).await
}

async fn missing(
    State(app): AppState,
    Device(me): Device,
    UrlPath(vault): UrlPath<String>,
    JsonBody(request): JsonBody<MissingRequest>,
) -> Reply<MissingResponse> {
    run(app, move |app| {
        if request.blobs.len() > MAX_ITEMS {
            return Err(Error::bad("za dużo treści naraz"));
        }
        app.db.check_access(&me.device_id, &vault)?;
        let mut missing = Vec::new();
        for blob in request.blobs {
            if !app.storage.has(&vault, &blob)? {
                missing.push(blob.hash);
            }
        }
        if !missing.is_empty() {
            app.storage.check_space(0)?;
        }
        Ok(MissingResponse { missing })
    })
    .await
}

async fn put_blob(
    State(app): AppState,
    Device(me): Device,
    UrlPath((vault, hash)): UrlPath<(String, String)>,
    Params(UploadQuery { size }): Params<UploadQuery>,
    body: Body,
) -> Reply<()> {
    let blob = Blob { hash: parse_hash(hash)?, size };
    let (id, db) = (vault.clone(), app.clone());
    blocking(move || db.db.check_access(&me.device_id, &id)).await?;
    let mut body = body.into_data_stream();
    let result = app.storage.put(&vault, &blob, &mut body).await;
    if result.is_err() {
        // Bez odebrania reszty klient zobaczyłby zerwane połączenie zamiast
        // powodu i ponawiałby wysyłanie bez końca.
        let _ = timeout(BODY_TIMEOUT, async { while let Some(Ok(_)) = body.next().await {} }).await;
    }
    result.map(Json)
}

async fn get_blob(
    State(app): AppState,
    Device(me): Device,
    UrlPath((vault, hash)): UrlPath<(String, String)>,
) -> Result<Response> {
    let hash = parse_hash(hash)?;
    let (file, size) = blocking(move || {
        app.db.check_access(&me.device_id, &vault)?;
        match std::fs::File::open(app.storage.blob_path(&vault, &hash)) {
            Ok(file) => {
                let size = file.metadata()?.len();
                Ok((file, size))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(Error::api(ErrorCode::BlobNotFound, "nie ma takiej treści"))
            }
            Err(e) => Err(e.into()),
        }
    })
    .await?;
    let body = Body::from_stream(ReaderStream::with_capacity(tokio::fs::File::from_std(file), 64 * 1024));
    let headers = [
        (CONTENT_TYPE, HeaderValue::from_static("application/octet-stream")),
        (CONTENT_LENGTH, HeaderValue::from(size)),
    ];
    Ok((headers, body).into_response())
}

fn parse_hash(hash: String) -> Result<Hash> {
    Hash::try_from(hash).map_err(|_| Error::bad("niepoprawny skrót"))
}

async fn push(
    State(app): AppState,
    Device(me): Device,
    UrlPath(vault): UrlPath<String>,
    JsonBody(request): JsonBody<PushRequest>,
) -> Reply<PushResponse> {
    run(app, move |app| {
        app.check_state_space()?;
        let synced = Default::default();
        let check = |op: &_| app.storage.check_op(&vault, op, &synced);
        let results = app.db.push(&me.device_id, &vault, &request, now_ms(), &check)?;
        if results.iter().any(|r| matches!(r, OpResult::Accepted { .. })) {
            app.vault_changed(&vault);
        }
        Ok(PushResponse { results })
    })
    .await
}

/// Sygnał „coś się zmieniło”, bez treści: zmiany pobiera zwykłe żądanie.
async fn events(
    State(app): AppState,
    Device(me): Device,
    UrlPath(vault): UrlPath<String>,
) -> Result<Sse<impl Stream<Item = std::result::Result<Event, Infallible>>>> {
    // Najpierw nasłuch, żeby zmiana tuż po sprawdzeniu nie umknęła.
    let changed = app.changed.subscribe();
    let stopping = app.stopping.subscribe();
    let watcher = Watcher { app, device: me.device_id, vault, changed, stopping };
    watcher.check().await?;
    // Pierwszy sygnał od razu: zmiany mogły przyjść przed połączeniem.
    let first = stream::once(async { Ok(Event::default().data("changed")) });
    let rest = stream::unfold(watcher, |mut watcher| async {
        watcher.next().await.then(|| (Ok(Event::default().data("changed")), watcher))
    });
    Ok(Sse::new(first.chain(rest)).keep_alive(KeepAlive::default()))
}

struct Watcher {
    app: Arc<App>,
    device: String,
    vault: String,
    changed: broadcast::Receiver<Option<String>>,
    stopping: watch::Receiver<bool>,
}

impl Watcher {
    async fn check(&self) -> Result<()> {
        let (app, device, vault) = (self.app.clone(), self.device.clone(), self.vault.clone());
        blocking(move || app.db.check_access(&device, &vault)).await
    }

    /// Czeka na zmianę. `false` = koniec (brak dostępu albo serwer się zamyka).
    async fn next(&mut self) -> bool {
        loop {
            let signal = tokio::select! {
                _ = self.stopping.wait_for(|stop| *stop) => return false,
                event = self.changed.recv() => match event {
                    Ok(Some(vault)) if vault != self.vault => continue,
                    Ok(None) => false,
                    Err(broadcast::error::RecvError::Closed) => return false,
                    // Przy zaległościach część sygnałów przepadła.
                    Ok(Some(_)) | Err(broadcast::error::RecvError::Lagged(_)) => true,
                },
                _ = tokio::time::sleep(ACCESS_CHECK) => false,
            };
            if self.check().await.is_err() {
                return false;
            }
            if signal {
                return true;
            }
        }
    }
}

// --- Panel (uprawnienia administratora sprawdza baza) ---

async fn overview(State(app): AppState, Device(me): Device) -> Reply<Overview> {
    run(app, move |app| {
        app.db.check_admin(&me.device_id)?;
        app.overview()
    })
    .await
}

async fn devices(State(app): AppState, Device(me): Device) -> Reply<Vec<DeviceInfo>> {
    run(app, move |app| app.db.devices(&me.device_id)).await
}

async fn update_device(
    State(app): AppState,
    Device(me): Device,
    UrlPath(id): UrlPath<String>,
    JsonBody(change): JsonBody<UpdateDevice>,
) -> Reply<DeviceInfo> {
    run(app, move |app| {
        let device = app.db.update_device(&me.device_id, &id, &change, now_ms())?;
        app.access_changed();
        Ok(device)
    })
    .await
}

async fn revoke_device(State(app): AppState, Device(me): Device, UrlPath(id): UrlPath<String>) -> Reply<()> {
    run(app, move |app| {
        app.db.revoke_device(&me.device_id, &id, now_ms())?;
        app.access_changed();
        Ok(())
    })
    .await
}

async fn create_pairing(
    State(app): AppState,
    Device(me): Device,
    JsonBody(request): JsonBody<CreatePairing>,
) -> Reply<Pairing> {
    run(app, move |app| app.db.create_pairing(Some(&me.device_id), &request, now_ms())).await
}

async fn history(
    State(app): AppState,
    Device(me): Device,
    UrlPath(vault): UrlPath<String>,
    Params(query): Params<HistoryQuery>,
) -> Reply<Vec<HistoryItem>> {
    run(app, move |app| app.db.history(&me.device_id, &vault, &query)).await
}

async fn restore(
    State(app): AppState,
    Device(me): Device,
    UrlPath(vault): UrlPath<String>,
    JsonBody(request): JsonBody<RestoreRequest>,
) -> Reply<OpResult> {
    run(app, move |app| {
        app.check_state_space()?;
        let synced = Default::default();
        let check = |op: &_| app.storage.check_op(&vault, op, &synced);
        let result = app.db.restore(&me.device_id, &vault, &request, now_ms(), &check)?;
        if matches!(result, OpResult::Accepted { .. }) {
            app.vault_changed(&vault);
        }
        Ok(result)
    })
    .await
}

async fn server_events(
    State(app): AppState,
    Device(me): Device,
    Params(query): Params<EventsQuery>,
) -> Reply<Vec<EventInfo>> {
    run(app, move |app| app.db.events(&me.device_id, query.before)).await
}

async fn not_found(uri: Uri) -> Error {
    if uri.path().starts_with("/api/") && !uri.path().starts_with("/api/v1/") {
        return Error::api(ErrorCode::UnsupportedApi, "serwer ma inną wersję API");
    }
    Error::not_found()
}

pub fn router(app: Arc<App>) -> Router {
    let api = Router::new()
        .route("/info", get(info))
        .route("/health", get(health))
        .route("/pair", post(pair))
        .route("/me", get(me))
        .route("/vaults", get(vaults).post(create_vault))
        .route("/vaults/{vault}/changes", get(changes))
        .route("/vaults/{vault}/blobs/missing", post(missing))
        .route("/vaults/{vault}/blobs/{hash}", put(put_blob).get(get_blob))
        .route("/vaults/{vault}/ops", post(push))
        .route("/vaults/{vault}/events", get(events))
        .route("/admin/overview", get(overview))
        .route("/admin/devices", get(devices))
        .route("/admin/devices/{id}", post(update_device).delete(revoke_device))
        .route("/admin/pairings", post(create_pairing))
        .route("/admin/vaults/{vault}/history", get(history))
        .route("/admin/vaults/{vault}/restore", post(restore))
        .route("/admin/events", get(server_events));
    Router::new()
        .nest("/api/v1", api)
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(MAX_JSON))
        .layer(axum::middleware::map_response(|mut response: Response| async {
            response.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response
        }))
        .with_state(app)
}

/// Obsługuje połączenia do czasu `stop`, a potem kończy rozpoczęte żądania.
pub async fn serve(listener: TcpListener, tls: Arc<ServerConfig>, app: Arc<App>, stop: impl Future<Output = ()>) {
    let acceptor = TlsAcceptor::from(tls);
    let service = TowerToHyperService::new(router(app.clone()));
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let graceful = GracefulShutdown::new();
    let mut http = hyper::server::conn::http1::Builder::new();
    http.timer(TokioTimer::new()).header_read_timeout(HEADER_TIMEOUT);

    let mut stop = std::pin::pin!(stop);
    loop {
        let accept = async {
            let slot = slots.clone().acquire_owned().await;
            (slot, listener.accept().await)
        };
        let (slot, stream) = tokio::select! {
            _ = &mut stop => break,
            (slot, accepted) = accept => match accepted {
                Ok((stream, _)) => (slot, stream),
                Err(e) => {
                    // Np. za dużo otwartych plików: nie próbujemy w kółko bez przerwy.
                    eprintln!("nowe połączenie: {e}");
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                }
            },
        };
        let (acceptor, service, http, watcher) = (acceptor.clone(), service.clone(), http.clone(), graceful.watcher());
        tokio::spawn(async move {
            let _slot = slot;
            let _ = stream.set_nodelay(true);
            if let Ok(Ok(stream)) = timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await {
                // Zerwane połączenie to nie błąd serwera.
                let _ = watcher.watch(http.serve_connection(TokioIo::new(stream), service)).await;
            }
        });
    }
    drop(listener);
    app.stopping.send_replace(true);
    let _ = timeout(SHUTDOWN_TIMEOUT, graceful.shutdown()).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubtful_host_status_is_unknown() {
        let path = std::env::temp_dir().join(format!("tw-host-{}", ulid::Ulid::new()));
        let check = |content: &str| {
            std::fs::write(&path, content).unwrap();
            host_status(&path, 10_000_000).is_some()
        };
        assert!(check(r#"{"time_ms": 9999000, "dyski": []}"#));
        assert!(check(r#"{"time_ms": 8200000}"#));
        for bad in [
            r#"{"time_ms": 8199999}"#,
            r#"{"time_ms": 10000001}"#,
            r#"{"time_ms": -9223372036854775808}"#,
            r#"{"time_ms": "9999000"}"#,
            "{}",
            "[]",
            "",
            r#"{"time_ms": 9999000"#,
        ] {
            assert!(!check(bad), "{bad}");
        }
        assert!(!check(&format!(r#"{{"time_ms": 9999000, "x": "{}"}}"#, "x".repeat(70_000))));
        std::fs::remove_file(&path).unwrap();
        assert!(host_status(&path, 10_000_000).is_none() && host_status(&std::env::temp_dir(), 0).is_none());
    }
}
