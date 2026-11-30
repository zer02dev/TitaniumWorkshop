//! Wątek synchronizacji jednego połączonego folderu.

use super::config::{folder_id, Link, Server};
use super::{lock, Result, Shared};
use crate::{Client, Error, HttpRemote};
use serde::Serialize;
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use titanium_sync::disk::{DiskFs, MAX_FILE_SIZE};
use titanium_sync::fs::Problem;
use titanium_sync::protocol::{Blob, Changes, Op, OpResult, Remote, RemoteError, RemoteResult, Version};
use titanium_sync::state::{JoinKind, StateError};
use titanium_sync::store::DiskStore;
use titanium_sync::{connect, sync, Approval, Hash, Paused, Report, SyncError, SyncPath, SyncResult};

/// Tyle czekamy na przerwę w zmianach plików (np. podczas pisania).
const QUIET: Duration = Duration::from_secs(2);
const MAX_QUIET: Duration = Duration::from_secs(10);
/// Sprawdzenie na wypadek, gdyby nie dotarł żaden sygnał.
const EVERY: Duration = Duration::from_secs(5 * 60);
const FIRST_RETRY: Duration = Duration::from_secs(2);
const MAX_RETRY: Duration = Duration::from_secs(2 * 60);
const SHUTDOWN: Duration = Duration::from_secs(3);
/// Tyle zmian nazw pamiętamy do pokazania.
const MAX_RENAMED: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Syncing,
    Synced,
    Offline,
    /// Czeka na odpowiedź użytkownika (`question`).
    Waiting,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Question {
    Join { join: JoinKind, upload: usize, download: usize, same: usize, different: usize },
    DeleteHere { paths: BTreeSet<SyncPath> },
    DeleteThere { paths: BTreeSet<SyncPath> },
    HistoryMismatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    pub root: PathBuf,
    pub vault_id: String,
    pub phase: Phase,
    pub message: Option<String>,
    /// Ostatni pełny przebieg od uruchomienia.
    pub synced_ms: Option<u64>,
    /// Treści przesłane w trwającym przebiegu.
    pub sent: u64,
    pub received: u64,
    /// Numer pytania: odpowiedź dotyczy tylko dokładnie tego pytania.
    pub question_id: u64,
    pub question: Option<Question>,
    /// Pomoże tylko połączenie od nowa.
    pub must_reconnect: bool,
    /// Czego nie udało się zsynchronizować: (ścieżka, powód).
    pub problems: Vec<(String, String)>,
    /// Pliki, które od uruchomienia dostały nową nazwę: (stara, nowa).
    pub renamed: Vec<(SyncPath, SyncPath)>,
    /// Pliki o tej samej nazwie, do których linki są niejednoznaczne.
    pub ambiguous: BTreeSet<SyncPath>,
}

impl Status {
    pub(super) fn new(link: &Link) -> Self {
        Self {
            root: link.root.clone(),
            vault_id: link.vault_id.clone(),
            phase: Phase::Syncing,
            message: None,
            synced_ms: None,
            sent: 0,
            received: 0,
            question_id: 0,
            question: None,
            must_reconnect: false,
            problems: Vec::new(),
            renamed: Vec::new(),
            ambiguous: BTreeSet::new(),
        }
    }

    /// Nowe pytanie dostaje nowy numer, a to samo zachowuje poprzedni.
    fn ask(&mut self, question: Question) {
        if self.question.as_ref() != Some(&question) {
            self.question_id += 1;
            self.question = Some(question);
        }
        self.phase = Phase::Waiting;
        self.message = None;
    }

    fn finished(&mut self, report: Report) {
        self.question = None;
        self.problems = report.problems.into_iter().map(|Problem { path, reason }| (path, reason)).collect();
        self.ambiguous = report.ambiguous;
        self.renamed.extend(report.renamed);
        let extra = self.renamed.len().saturating_sub(MAX_RENAMED);
        self.renamed.drain(..extra);
    }
}

enum Event {
    Files,
    /// Sygnał z serwera. Nie przerywa czekania na koniec zmian plików.
    Server,
    /// Prośba użytkownika.
    Now,
    Approved(Approval),
    Stop,
}

pub struct Worker {
    events: Sender<Event>,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<Status>>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub(super) fn start(shared: Arc<Shared>, link: Link, server: Server) -> Self {
        let (events, inbox) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(Status::new(&link)));
        let runner = Runner {
            shared,
            link,
            server,
            events: events.clone(),
            stop: stop.clone(),
            status: status.clone(),
            client: None,
            watching: false,
            disk: None,
            store: None,
        };
        let thread = Some(thread::spawn(move || runner.run(inbox)));
        Self { events, stop, status, thread }
    }

    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    pub fn files_changed(&self) {
        let _ = self.events.send(Event::Files);
    }

    pub fn sync_now(&self) {
        let _ = self.events.send(Event::Now);
    }

    /// Zwraca `true`, jeśli trzeba połączyć folder od nowa. Zgoda dotyczy
    /// tego, co jest w pytaniu, a nie danych z interfejsu.
    pub(super) fn answer(&self, id: u64, accept: bool) -> Result<bool> {
        let mut status = lock(&self.status);
        let question = status.question.clone().filter(|_| status.question_id == id);
        let question = question.ok_or("Sytuacja się zmieniła. Sprawdź nowe podsumowanie.")?;
        let approval = match question {
            Question::Join { join, .. } if accept => Approval { join: Some(join), ..Approval::default() },
            Question::Join { .. } => return Err("Aby nie łączyć vaulta, przestań go synchronizować".into()),
            Question::DeleteHere { paths } if accept => {
                Approval { delete_here: paths, ..Approval::default() }
            }
            Question::DeleteThere { paths } if accept => {
                Approval { delete_there: paths, ..Approval::default() }
            }
            Question::HistoryMismatch if !accept => return Ok(false),
            _ => return Ok(true),
        };
        status.question = None;
        status.phase = Phase::Syncing;
        let _ = self.events.send(Event::Approved(approval));
        Ok(false)
    }

    /// Zatrzymuje wątek i krótko czeka, aż skończy.
    pub fn stop_and_wait(mut self) {
        let thread = self.thread.take();
        drop(self);
        let start = Instant::now();
        while thread.as_ref().is_some_and(|t| !t.is_finished()) && start.elapsed() < SHUTDOWN {
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Worker {
    /// Nie czeka na koniec: przebieg zatrzyma się w bezpiecznym miejscu,
    /// a blokada stanu nie wpuści drugiego.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.events.send(Event::Stop);
    }
}

/// Co zrobić po przebiegu.
enum Next {
    /// Czekaj na zmiany.
    Wait,
    /// Pliki zmieniały się w trakcie albo kończy się poprzedni przebieg.
    Soon,
    /// Spróbuj później. Zmiany plików nie przyspieszają kolejnej próby.
    Retry,
}

struct Runner {
    shared: Arc<Shared>,
    link: Link,
    server: Server,
    events: Sender<Event>,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<Status>>,
    client: Option<Client>,
    watching: bool,
    disk: Option<DiskFs>,
    store: Option<DiskStore>,
}

impl Runner {
    fn run(mut self, inbox: Receiver<Event>) {
        let mut approval = Approval::default();
        let mut retry = FIRST_RETRY;
        while !self.stopped() {
            let next = self.pass(&mut approval);
            let wait = match next {
                Next::Wait => EVERY,
                Next::Soon => QUIET,
                Next::Retry => retry,
            };
            retry = match next {
                Next::Retry => (retry * 2).min(MAX_RETRY),
                _ => FIRST_RETRY,
            };
            if !wait_for(&inbox, wait, matches!(next, Next::Wait), &mut approval) {
                break;
            }
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn update(&self, f: impl FnOnce(&mut Status)) {
        let changed = {
            let mut status = lock(&self.status);
            let before = status.clone();
            f(&mut status);
            *status != before
        };
        // Po zatrzymaniu ten stan nikogo już nie interesuje.
        if changed && !self.stopped() {
            self.shared.host.changed();
        }
    }

    fn fail(&self, phase: Phase, message: impl ToString) -> Next {
        self.update(|s| {
            s.phase = phase;
            s.message = Some(message.to_string());
            // Na pytanie nie można odpowiedzieć, dopóki nie wiadomo, czy jest aktualne.
            s.question = None;
        });
        Next::Retry
    }

    fn pass(&mut self, approval: &mut Approval) -> Next {
        self.update(|s| {
            s.must_reconnect = false;
            s.sent = 0;
            s.received = 0;
        });
        match self.try_pass(approval) {
            Ok(SyncResult::Done(report)) => {
                *approval = Approval::default();
                let again = report.again;
                self.update(|s| {
                    s.finished(report);
                    s.message = None;
                    s.phase = if again { Phase::Syncing } else { Phase::Synced };
                    if !again {
                        s.synced_ms = Some(now_ms());
                    }
                });
                if again { Next::Soon } else { Next::Wait }
            }
            Ok(SyncResult::Paused(paused)) => {
                // Zgoda na coś innego niż obecne pytanie już nie obowiązuje.
                *approval = Approval::default();
                self.update(|s| s.ask(question(paused)));
                Next::Wait
            }
            Err(Failure::Stop(phase, message)) => self.fail(phase, message),
            Err(Failure::Reconnect(message)) => {
                let next = self.fail(Phase::Error, message);
                self.update(|s| s.must_reconnect = true);
                next
            }
            Err(Failure::Busy) => Next::Soon,
        }
    }

    fn try_pass(&mut self, approval: &Approval) -> std::result::Result<SyncResult, Failure> {
        check_folder(&self.shared, &self.link)?;
        let client = match &self.client {
            Some(client) => client.clone(),
            None => {
                let client = self.shared.client(&self.server).map_err(|e| Failure::Stop(Phase::Error, e))?;
                client.info().map_err(Failure::from_client)?;
                self.client.insert(client).clone()
            }
        };
        if !self.watching {
            self.watching = true;
            watch(client.clone(), self.link.vault_id.clone(), self.events.clone(), self.stop.clone());
        }
        if self.store.is_none() {
            self.store = Some(open_store(&self.shared, &self.link, &self.server)?);
        }
        if self.disk.is_none() {
            self.disk = Some(open_disk(&self.shared, &self.link)?);
        }
        let (Some(store), Some(disk)) = (&mut self.store, &mut self.disk) else {
            return Err(Failure::Busy);
        };
        let mut remote = Counted::new(client, &self.link, &self.status, &self.shared);
        match sync(disk, &mut remote, store, approval, &self.stop) {
            Ok(result) => Ok(result),
            Err(e) => {
                if matches!(e, SyncError::State(_)) {
                    // Otwieramy od nowa: po błędzie nie wiadomo, co jest na dysku.
                    self.store = None;
                }
                let failure = Failure::from_sync(e);
                if matches!(failure, Failure::Stop(Phase::Offline, _)) {
                    // Po powrocie połączenia serwer mógł mieć już inną wersję.
                    self.client = None;
                }
                Err(failure)
            }
        }
    }
}

enum Failure {
    Stop(Phase, String),
    Reconnect(String),
    /// Poprzedni przebieg tego folderu jeszcze się kończy.
    Busy,
}

impl Failure {
    fn from_client(e: Error) -> Self {
        let phase = if matches!(e, Error::Api(..)) { Phase::Error } else { Phase::Offline };
        Self::Stop(phase, e.to_string())
    }

    fn from_sync(e: SyncError) -> Self {
        match e {
            SyncError::Cancelled | SyncError::State(StateError::Locked) => Self::Busy,
            SyncError::Remote(RemoteError::Offline(_)) => Self::Stop(Phase::Offline, e.to_string()),
            SyncError::State(StateError::Corrupted(_)) | SyncError::OtherVault | SyncError::NotConnected => {
                Self::Reconnect(e.to_string())
            }
            e => Self::Stop(Phase::Error, e.to_string()),
        }
    }
}

/// Folder musi być tym, który połączono, i nie może synchronizować go nic innego.
fn check_folder(shared: &Shared, link: &Link) -> std::result::Result<(), Failure> {
    if let Some(name) = shared.host.synced_by(&link.root) {
        let message = format!("Ten folder synchronizuje też {name}. Przenieś vault poza {name}.");
        return Err(Failure::Stop(Phase::Error, message));
    }
    match folder_id(&link.root) {
        Ok(id) if id == link.folder => Ok(()),
        Ok(_) => Err(Failure::Reconnect(
            "W tym miejscu jest inny folder niż wcześniej, np. odtworzony z kopii. Sprawdź pliki i połącz go od nowa.".into(),
        )),
        Err(e) => Err(Failure::Stop(Phase::Error, format!("folder vaulta jest niedostępny: {e}"))),
    }
}

fn open_store(shared: &Shared, link: &Link, server: &Server) -> std::result::Result<DiskStore, Failure> {
    let mut store = DiskStore::open(shared.state_dir(link)).map_err(|e| Failure::from_sync(e.into()))?;
    connect(&mut store, &link.vault_id, &server.me.device_id).map_err(Failure::from_sync)?;
    Ok(store)
}

fn open_disk(shared: &Shared, link: &Link) -> std::result::Result<DiskFs, Failure> {
    DiskFs::new(&link.root, shared.recovery_dir(), shared.files.clone(), MAX_FILE_SIZE)
        .map_err(|e| Failure::from_sync(e.into()))
}

fn question(paused: Paused) -> Question {
    match paused {
        Paused::Join { kind, upload, download, same, different } => {
            Question::Join { join: kind, upload, download, same, different }
        }
        Paused::DeleteHere(paths) => Question::DeleteHere { paths },
        Paused::DeleteThere(paths) => Question::DeleteThere { paths },
        Paused::HistoryMismatch => Question::HistoryMismatch,
    }
}

/// Czeka na powód do kolejnego przebiegu. `false` = koniec pracy.
fn wait_for(inbox: &Receiver<Event>, wait: Duration, on_files: bool, approval: &mut Approval) -> bool {
    let deadline = Instant::now() + wait;
    // Po pierwszej zmianie plików: do kiedy najpóźniej czekamy na przerwę.
    let mut limit: Option<Instant> = None;
    let mut until = deadline;
    loop {
        match inbox.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(Event::Files) if on_files => {
                let now = Instant::now();
                let limit = *limit.get_or_insert(now + MAX_QUIET);
                until = (now + QUIET).min(limit).min(deadline);
            }
            Ok(Event::Files) => {}
            Ok(Event::Server) if limit.is_some() => {}
            Ok(Event::Server | Event::Now) | Err(RecvTimeoutError::Timeout) => return true,
            Ok(Event::Approved(new)) => {
                *approval = new;
                return true;
            }
            Ok(Event::Stop) | Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
}

/// Osobny wątek czeka na sygnały z serwera i po zerwaniu łączy się ponownie.
fn watch(client: Client, vault: String, events: Sender<Event>, stop: Arc<AtomicBool>) {
    thread::spawn(move || {
        let mut retry = FIRST_RETRY;
        while !stop.load(Ordering::SeqCst) {
            let mut connected = false;
            let _ = client.watch(&vault, &mut |changed| {
                connected = true;
                !stop.load(Ordering::SeqCst) && (!changed || events.send(Event::Server).is_ok())
            });
            retry = if connected { FIRST_RETRY } else { (retry * 2).min(MAX_RETRY) };
            let until = Instant::now() + retry;
            while Instant::now() < until && !stop.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(250));
            }
        }
    });
}

/// Pierwsze pobranie do pustego folderu. Kończy się, gdy vault jest kompletny.
pub(super) fn download(shared: &Arc<Shared>, link: &Link, server: &Server, status: &Arc<Mutex<Status>>) -> Result<()> {
    let run = || -> std::result::Result<(), Failure> {
        check_folder(shared, link)?;
        let client = shared.client(server).map_err(|e| Failure::Stop(Phase::Error, e))?;
        client.info().map_err(Failure::from_client)?;
        let mut store = open_store(shared, link, server)?;
        let mut disk = open_disk(shared, link)?;
        let mut remote = Counted::new(client, link, status, shared);
        // Folder jest pusty, więc zgoda na samo pobranie niczego nie zmieni.
        let approval = Approval { join: Some(JoinKind::Download), ..Approval::default() };
        let never = AtomicBool::new(false);
        match sync(&mut disk, &mut remote, &mut store, &approval, &never).map_err(Failure::from_sync)? {
            SyncResult::Done(_) => Ok(()),
            SyncResult::Paused(_) => Err(Failure::Stop(
                Phase::Error,
                "Sytuacja zmieniła się w trakcie pobierania. Wybierz inny, pusty folder.".into(),
            )),
        }
    };
    run().map_err(|failure| match failure {
        Failure::Stop(_, message) | Failure::Reconnect(message) => message,
        Failure::Busy => "Ten folder jest już synchronizowany".into(),
    })
}

/// Serwer, który liczy przesłane treści i pokazuje postęp.
struct Counted<'a> {
    inner: HttpRemote,
    status: &'a Mutex<Status>,
    shared: &'a Shared,
    shown: Instant,
}

impl<'a> Counted<'a> {
    fn new(client: Client, link: &Link, status: &'a Mutex<Status>, shared: &'a Shared) -> Self {
        Self { inner: HttpRemote::new(client, &link.vault_id), status, shared, shown: Instant::now() }
    }

    fn count(&mut self, f: impl FnOnce(&mut Status)) {
        {
            let mut status = lock(self.status);
            status.phase = Phase::Syncing;
            status.message = None;
            f(&mut status);
        }
        if self.shown.elapsed() > Duration::from_millis(500) {
            self.shown = Instant::now();
            self.shared.host.changed();
        }
    }
}

impl Remote for Counted<'_> {
    fn changes(&mut self, cursor: &Version, tip: &Version) -> RemoteResult<Changes> {
        self.inner.changes(cursor, tip)
    }

    fn missing_blobs(&mut self, blobs: &[Blob]) -> RemoteResult<Vec<Hash>> {
        self.inner.missing_blobs(blobs)
    }

    fn put_blob(&mut self, blob: &Blob, content: &mut dyn Read) -> RemoteResult<()> {
        self.count(|_| ());
        self.inner.put_blob(blob, content)?;
        self.count(|s| s.sent += 1);
        Ok(())
    }

    fn get_blob(&mut self, hash: &Hash, out: &mut dyn Write) -> RemoteResult<()> {
        self.count(|_| ());
        self.inner.get_blob(hash, out)?;
        self.count(|s| s.received += 1);
        Ok(())
    }

    fn push(&mut self, tip: &Version, ops: &[Op]) -> RemoteResult<Vec<OpResult>> {
        self.inner.push(tip, ops)
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_a_pause_in_changes_but_not_when_offline() {
        let (tx, rx) = channel();
        let mut approval = Approval::default();
        let long = Duration::from_secs(60);

        tx.send(Event::Files).unwrap();
        let start = Instant::now();
        assert!(wait_for(&rx, long, true, &mut approval));
        assert!(start.elapsed() >= QUIET && start.elapsed() < MAX_QUIET);

        // Sygnał z serwera nie skraca czekania, ale bez zmian plików działa od razu.
        tx.send(Event::Files).unwrap();
        tx.send(Event::Server).unwrap();
        let start = Instant::now();
        assert!(wait_for(&rx, long, true, &mut approval));
        assert!(start.elapsed() >= QUIET);
        tx.send(Event::Server).unwrap();
        assert!(wait_for(&rx, long, true, &mut approval));

        // Bez połączenia zmiany plików nie wywołują kolejnych prób.
        tx.send(Event::Files).unwrap();
        let start = Instant::now();
        assert!(wait_for(&rx, QUIET / 4, false, &mut approval));
        assert!(start.elapsed() >= QUIET / 4);

        tx.send(Event::Approved(Approval { join: Some(JoinKind::Merge), ..Approval::default() })).unwrap();
        assert!(wait_for(&rx, long, false, &mut approval));
        assert_eq!(approval.join, Some(JoinKind::Merge));
        tx.send(Event::Stop).unwrap();
        assert!(!wait_for(&rx, long, true, &mut approval));
    }
}
