//! Silnik synchronizacji: jeden przebieg dla jednego vaulta.
//!
//! Przebieg można przerwać w każdym miejscu i uruchomić od nowa:
//! - zmiany z serwera zapisujemy trwale w stanie, zanim ruszymy pliki,
//! - operację zapisujemy trwale w kolejce, zanim ją wyślemy,
//! - wersję z konfliktu zapisujemy trwale, zanim zmienimy główny plik,
//! - bazę aktualizujemy dopiero po zmianie pliku. Gdy tego zabraknie,
//!   następny przebieg zobaczy, że plik jest już taki jak na serwerze.

use crate::fs::{Outcome, Problem, Scan, Staged, VaultFs};
use crate::hash::{Hash, Hasher};
use crate::merge::{self, is_mergeable, Merge};
use crate::names::{Clash, Names};
use crate::path::{SyncPath, CONFLICTS, VAULT_TOML};
use crate::protocol::{Blob, Op, OpResult, Remote, RemoteError, Version};
use crate::state::{
    Change, Deleted, FileState, Join, JoinKind, Rev, Side, State, StateError, StateResult, StateStore,
};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use titanium_core::frontmatter;
use ulid::Ulid;

/// Tyle razy w jednym przebiegu wracamy do zmian, które pojawiły się w trakcie.
const MAX_ROUNDS: usize = 5;
/// Operacje w jednym żądaniu.
const BATCH: usize = 100;
/// Po tylu plikach zapisujemy stan.
const SAVE_EVERY: usize = 64;
/// Więcej usunięć (i ponad 25% plików) w czasie `RECENT_MS` wymaga zgody.
const MANY_DELETES: usize = 20;
const RECENT_MS: u64 = 60 * 60 * 1000;

/// Zgody użytkownika na to, co zatrzymało poprzedni przebieg.
#[derive(Debug, Clone, Default)]
pub struct Approval {
    pub join: Option<JoinKind>,
    /// Pliki, które wolno usunąć na tym urządzeniu.
    pub delete_here: BTreeSet<SyncPath>,
    /// Pliki, których usunięcie wolno wysłać na serwer.
    pub delete_there: BTreeSet<SyncPath>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncResult {
    Done(Report),
    Paused(Paused),
}

/// Synchronizacja czeka na decyzję użytkownika.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Paused {
    /// Pierwsze połączenie: podsumowanie do zatwierdzenia.
    Join { kind: JoinKind, upload: usize, download: usize, same: usize, different: usize },
    /// Dużo usunięć na tym urządzeniu.
    DeleteHere(BTreeSet<SyncPath>),
    /// Dużo usunięć do wysłania.
    DeleteThere(BTreeSet<SyncPath>),
    /// Serwer ma inną historię, np. odtworzono go z kopii. Po zgodzie
    /// trzeba wywołać [`reset`] i połączyć vault od nowa, bez usuwania.
    HistoryMismatch,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub uploaded: usize,
    pub downloaded: usize,
    pub deleted_here: usize,
    pub deleted_there: usize,
    pub merged: BTreeSet<SyncPath>,
    pub conflicts: BTreeSet<SyncPath>,
    /// Pliki, które dostały nową nazwę: (stara, nowa).
    pub renamed: Vec<(SyncPath, SyncPath)>,
    /// Pliki jednego projektu o tej samej nazwie: linki do nich są niejednoznaczne.
    pub ambiguous: BTreeSet<SyncPath>,
    /// Czego nie udało się zsynchronizować i dlaczego.
    pub problems: Vec<Problem>,
    /// Pliki zmieniały się w trakcie: trzeba uruchomić kolejny przebieg.
    pub again: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("ten vault nie jest połączony z serwerem")]
    NotConnected,
    #[error("folder nie jest poprawnym vaultem: {0}")]
    BadVault(String),
    #[error("w tym folderze jest inny vault")]
    OtherVault,
    #[error("przerwano synchronizację")]
    Cancelled,
    #[error("niepoprawna odpowiedź serwera: {0}")]
    Protocol(String),
    #[error(transparent)]
    Remote(#[from] RemoteError),
    #[error(transparent)]
    State(#[from] StateError),
    #[error("błąd plików vaulta: {0}")]
    Files(#[from] io::Error),
}

/// Przygotowuje stan nowego połączenia. Niczego jeszcze nie synchronizuje.
///
/// Po ponownym sparowaniu urządzenie ma nowy identyfikator, ale wspólna
/// historia zostaje. Kolejkę trzeba przygotować od nowa, bo serwer nie uzna
/// operacji wysłanych ze starego identyfikatora. Te, które już przyjął,
/// wrócą jako zwykłe zmiany z serwera.
pub fn connect(store: &mut dyn StateStore, vault_id: &str, device_id: &str) -> Result<(), SyncError> {
    match store.load()? {
        Some(state) if state.vault_id == vault_id && state.device_id == device_id => Ok(()),
        Some(state) if state.vault_id == vault_id => {
            let state = State { device_id: device_id.into(), outbox: Vec::new(), ..state };
            Ok(store.save(&state)?)
        }
        Some(_) => Err(SyncError::OtherVault),
        None => Ok(store.save(&State::new(vault_id, device_id))?),
    }
}

/// Zapomina wspólną historię po `HistoryMismatch`. Następny przebieg zacznie
/// od podglądu, jak przy pierwszym połączeniu. Plików nie zmienia.
pub fn reset(store: &mut dyn StateStore) -> Result<(), SyncError> {
    let old = store.load()?.ok_or(SyncError::NotConnected)?;
    Ok(store.save(&State::new(&old.vault_id, &old.device_id))?)
}

/// Wykonuje jeden przebieg. `cancel` przerywa go w bezpiecznym miejscu.
pub fn sync(
    fs: &mut dyn VaultFs,
    remote: &mut dyn Remote,
    store: &mut dyn StateStore,
    approval: &Approval,
    cancel: &AtomicBool,
) -> Result<SyncResult, SyncError> {
    let state = store.load()?.ok_or(SyncError::NotConnected)?;
    let mut run = Run {
        fs,
        remote,
        store,
        approval,
        cancel,
        state,
        unsaved: Vec::new(),
        scan: Scan::default(),
        names: Names::default(),
        rejected: BTreeMap::new(),
        arrived: BTreeSet::new(),
        report: Report::default(),
    };
    let result = run.run();
    // Także po przerwaniu zachowaj to, co już zrobiono na dysku.
    let saved = run.save();
    match result {
        Ok(()) => {
            saved?;
            Ok(SyncResult::Done(run.report))
        }
        Err(Stop::Paused(paused)) => {
            saved?;
            Ok(SyncResult::Paused(paused))
        }
        Err(Stop::Error(e)) => Err(e),
    }
}

/// Powód zakończenia przebiegu przed końcem.
enum Stop {
    Paused(Paused),
    Error(SyncError),
}

impl<E: Into<SyncError>> From<E> for Stop {
    fn from(e: E) -> Self {
        match e.into() {
            SyncError::Remote(RemoteError::HistoryMismatch) => Self::Paused(Paused::HistoryMismatch),
            e => Self::Error(e),
        }
    }
}

type Step<T = ()> = Result<T, Stop>;

struct Run<'a> {
    fs: &'a mut dyn VaultFs,
    remote: &'a mut dyn Remote,
    store: &'a mut dyn StateStore,
    approval: &'a Approval,
    cancel: &'a AtomicBool,
    state: State,
    /// Zmiany w `state`, których nie ma jeszcze na dysku.
    unsaved: Vec<Change>,
    /// Pliki na dysku. Aktualizowane po każdej naszej zmianie.
    scan: Scan,
    /// Nazwy plików z `scan`.
    names: Names,
    /// Wersje odrzucone przez serwer w tym przebiegu.
    rejected: BTreeMap<SyncPath, (Option<Blob>, String)>,
    /// Pliki, które w tym przebiegu pojawiły się na dysku.
    arrived: BTreeSet<SyncPath>,
    report: Report,
}

impl Run<'_> {
    fn run(&mut self) -> Step {
        for _ in 0..MAX_ROUNDS {
            self.report.again = false;
            self.report.problems.clear();
            self.round()?;
            if !self.report.again {
                break;
            }
        }
        if matches!(self.state.join, Join::Running(_)) && !self.report.again {
            self.set(Change::Join(Join::Done));
        }
        self.save()?;
        if self.store.is_long() {
            self.store.save(&self.state)?;
        }
        self.store.retain_bases(&self.state.needed_bases())?;
        self.find_ambiguous();
        Ok(())
    }

    fn round(&mut self) -> Step {
        self.check_cancel()?;
        self.scan = self.fs.scan()?;
        self.check_identity()?;
        self.pull()?;
        // Operacje z przerwanego przebiegu: najpierw poznaj ich wynik.
        self.flush()?;
        self.respell();
        self.names = self.scan.names();
        self.report.problems.append(&mut self.scan.problems);
        self.check_join()?;
        self.check_incoming_deletes()?;
        self.reconcile_all()?;
        self.save()?;
        self.queue_local_changes()?;
        self.save()?;
        self.flush()
    }

    // --- Stan ---

    fn set(&mut self, change: Change) {
        self.state.apply(change.clone());
        self.unsaved.push(change);
    }

    fn save(&mut self) -> StateResult<()> {
        if !self.unsaved.is_empty() {
            self.store.append(&self.unsaved)?;
            self.unsaved.clear();
        }
        Ok(())
    }

    /// Wersja z serwera jest już uwzględniona na dysku.
    fn settle(&mut self, path: &SyncPath) -> Step {
        let remote = self.state.file(path).remote;
        self.set(Change::File(path.clone(), FileState { base: remote.clone(), remote }));
        if self.unsaved.len() >= SAVE_EVERY {
            self.save()?;
        }
        Ok(())
    }

    fn check_cancel(&self) -> Step {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(SyncError::Cancelled.into());
        }
        Ok(())
    }

    fn problem(&mut self, path: &SyncPath, reason: impl ToString) {
        self.report.problems.push(Problem { path: path.to_string(), reason: reason.to_string() });
    }

    /// Błąd jednego pliku nie zatrzymuje reszty, ale pełny dysk tak.
    fn file_error(&mut self, path: &SyncPath, e: io::Error) -> Step {
        if matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded) {
            return Err(e.into());
        }
        self.problem(path, e);
        Ok(())
    }

    // --- Skan ---

    /// Zły albo brakujący `vault.toml` (np. odłączony dysk) zatrzymuje wszystko.
    fn check_identity(&mut self) -> Step {
        let path = vault_toml()?;
        if let Some(blob) = self.scan.files.get(&path).cloned() {
            let Some(content) = self.read_local(&path, &blob)? else {
                return Err(SyncError::BadVault("vault.toml zmienił się w trakcie odczytu".into()).into());
            };
            return match vault_id(&content) {
                Some(id) if id == self.state.vault_id => Ok(()),
                Some(_) => Err(SyncError::OtherVault.into()),
                None => Err(SyncError::BadVault("nie można odczytać .titanium/vault.toml".into()).into()),
            };
        }
        let empty = self.scan.files.is_empty() && self.scan.held.is_empty();
        let synced = self.state.files.values().any(|f| f.base.is_some()) || !self.state.outbox.is_empty();
        if empty && !synced {
            return Ok(());
        }
        Err(SyncError::BadVault("brakuje .titanium/vault.toml".into()).into())
    }

    /// Nowe pliki dostają pisownię folderów znaną z serwera. Na macOS
    /// i Windows to ten sam folder, więc na dysku nic się nie zmienia.
    fn respell(&mut self) {
        let known = self.remote_names();
        let files = std::mem::take(&mut self.scan.files);
        for (path, blob) in files {
            let tracked = self.state.files.get(&path).is_some_and(|f| f.base_blob().is_some());
            let name = if tracked { path } else { known.respell(&path) };
            self.scan.files.insert(name, blob);
        }
    }

    fn remote_names(&self) -> Names {
        let mut names = Names::default();
        for (path, file) in &self.state.files {
            if file.remote_blob().is_some() {
                names.insert(path);
            }
        }
        names
    }

    fn local(&self, path: &SyncPath) -> Option<Blob> {
        self.scan.files.get(path).cloned()
    }

    fn set_local(&mut self, path: &SyncPath, blob: Option<Blob>) {
        match blob {
            Some(blob) => {
                if self.scan.files.insert(path.clone(), blob).is_none() {
                    self.names.insert(path);
                    self.arrived.insert(path.clone());
                }
            }
            None => {
                self.scan.files.remove(path);
                self.names.remove(path);
            }
        }
    }

    /// Mały plik z dysku. `None`, jeśli nie ma już treści `blob`.
    fn read_local(&mut self, path: &SyncPath, blob: &Blob) -> Step<Option<Vec<u8>>> {
        let mut content = Vec::new();
        let read = self.fs.open(path).and_then(|r| r.take(blob.size + 1).read_to_end(&mut content));
        match read {
            Ok(_) if Hash::of(&content) == blob.hash => Ok(Some(content)),
            Ok(_) => Ok(self.changed()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(self.changed()),
            Err(e) => {
                self.file_error(path, e)?;
                Ok(None)
            }
        }
    }

    /// Plik zmienił się w trakcie: zajmie się nim kolejna runda.
    fn changed<T>(&mut self) -> Option<T> {
        self.report.again = true;
        None
    }

    // --- Pobieranie ---

    /// Dopisuje zmiany z serwera do stanu. Plików jeszcze nie zmienia.
    fn pull(&mut self) -> Step {
        loop {
            self.check_cancel()?;
            let page = self.remote.changes(&self.state.cursor, &self.state.tip)?;
            if page.more && page.entries.is_empty() {
                return Err(protocol("pusta strona zmian"));
            }
            let mut cursor = self.state.cursor.clone();
            for entry in page.entries {
                let own = self.state.outbox.iter().find(|op| op.op_id == entry.op.op_id);
                let valid = entry.follows(&cursor)
                    && (entry.version.seq != self.state.tip.seq || entry.version == self.state.tip)
                    && own.is_none_or(|op| *op == entry.op && entry.device_id == self.state.device_id);
                if !valid {
                    return Err(protocol("wpis nie pasuje do historii"));
                }
                let own = own.is_some();
                cursor = entry.version.clone();
                self.record(&entry.op, entry.version, own);
            }
            // Wpisy i kursor trafiają do jednej paczki.
            if cursor != self.state.cursor {
                self.set(Change::Cursor(cursor));
            }
            self.save()?;
            if !page.more {
                return Ok(());
            }
        }
    }

    /// Zapamiętuje wersję z serwera. Wersje nigdy się nie cofają.
    fn record(&mut self, op: &Op, version: Version, own: bool) {
        let newer = |old: &Option<Rev>| old.as_ref().is_none_or(|o| o.version.seq < version.seq);
        let mut file = self.state.file(&op.path);
        let rev = Rev { version: version.clone(), blob: op.blob.clone() };
        let before = file.clone();
        if newer(&file.remote) {
            file.remote = Some(rev.clone());
        }
        if own && newer(&file.base) {
            file.base = Some(rev);
        }
        if file != before {
            self.set(Change::File(op.path.clone(), file));
        }
        if own {
            self.set(Change::Unqueue(op.op_id.clone()));
        }
    }

    /// Mała treść z serwera (albo już znana). `None` = problem zgłoszony.
    fn fetch(&mut self, path: &SyncPath, blob: &Blob) -> Step<Option<Vec<u8>>> {
        if let Some(content) = self.store.base(&blob.hash) {
            return Ok(Some(content));
        }
        let mut out = Capped { content: Vec::new(), max: blob.size, over: false };
        match self.remote.get_blob(&blob.hash, &mut out) {
            _ if out.over => {
                self.problem(path, DAMAGED);
                Ok(None)
            }
            Ok(()) if Hash::of(&out.content) == blob.hash => Ok(Some(out.content)),
            Ok(()) => {
                self.problem(path, DAMAGED);
                Ok(None)
            }
            Err(e) => self.download_error(path, e),
        }
    }

    fn download_error<T>(&mut self, path: &SyncPath, e: RemoteError) -> Step<Option<T>> {
        match e {
            RemoteError::BlobNotFound(_) | RemoteError::BlobMismatch | RemoteError::BlobRejected(_) => {
                self.problem(path, e);
                Ok(None)
            }
            e => Err(e.into()),
        }
    }

    fn stage_bytes(&mut self, path: &SyncPath, content: &[u8]) -> Step<Option<Staged>> {
        match self.fs.stage(&blob_of(content), &mut |w| w.write_all(content)) {
            Ok(staged) => Ok(Some(staged)),
            Err(e) => {
                self.file_error(path, e)?;
                Ok(None)
            }
        }
    }

    /// Pobiera wersję z serwera do pliku roboczego. Treść potrzebną później
    /// do scalania zapisuje też jako bazową.
    fn download(&mut self, path: &SyncPath, blob: &Blob) -> Step<Option<Staged>> {
        if is_mergeable(path, blob.size) {
            let Some(content) = self.fetch(path, blob)? else {
                return Ok(None);
            };
            if path.as_str() == VAULT_TOML && vault_id(&content).as_ref() != Some(&self.state.vault_id) {
                self.problem(path, "na serwerze są ustawienia innego vaulta");
                return Ok(None);
            }
            self.store.put_base(&content)?;
            return self.stage_bytes(path, &content);
        }
        let mut failed = None;
        let remote = &mut *self.remote;
        let staged = self.fs.stage(blob, &mut |out| {
            let mut out = WatchedWrite { out, error: None };
            let result = remote.get_blob(&blob.hash, &mut out);
            match (result, out.error) {
                // Pełny dysk albo za długa treść, a nie błąd sieci.
                (_, Some(e)) => Err(e),
                (Ok(()), None) => Ok(()),
                (Err(e), None) => {
                    failed = Some(e);
                    Err(ErrorKind::Other.into())
                }
            }
        });
        match (staged, failed) {
            (Ok(staged), None) => Ok(Some(staged)),
            (_, Some(e)) => self.download_error(path, e),
            (Err(e), None) if e.kind() == ErrorKind::InvalidData => {
                self.problem(path, DAMAGED);
                Ok(None)
            }
            (Err(e), None) => {
                self.file_error(path, e)?;
                Ok(None)
            }
        }
    }

    // --- Zgody ---

    fn check_join(&mut self) -> Step {
        if self.state.join != Join::Pending {
            return Ok(());
        }
        let remote: BTreeMap<&SyncPath, &Blob> =
            self.state.files.iter().filter_map(|(p, f)| Some((p, f.remote_blob()?))).collect();
        let local = &self.scan.files;
        if remote.is_empty() && local.is_empty() {
            return Err(SyncError::BadVault("folder i serwer są puste".into()).into());
        }
        let kind = if remote.is_empty() {
            JoinKind::Upload
        } else if !local.keys().any(SyncPath::is_content) {
            JoinKind::Download
        } else {
            JoinKind::Merge
        };
        if self.approval.join == Some(kind) {
            self.set(Change::Join(Join::Running(kind)));
            return Ok(self.save()?);
        }
        let same = local.iter().filter(|(p, b)| remote.get(p) == Some(b)).count();
        let common = local.keys().filter(|p| remote.contains_key(p)).count();
        Err(Stop::Paused(Paused::Join {
            kind,
            upload: local.len() - common,
            download: remote.len() - common,
            same,
            different: common - same,
        }))
    }

    fn check_incoming_deletes(&mut self) -> Step {
        let mut deletes = BTreeMap::new();
        let mut created = Vec::new();
        for (path, file) in self.state.files.iter().filter(|(p, f)| !f.settled() && !self.scan.is_held(p)) {
            let local = self.scan.files.get(path);
            match (local, file.remote_blob()) {
                (Some(l), None) if file.base_blob() == Some(l) => {
                    deletes.insert(path.clone(), l.hash.clone());
                }
                (None, Some(r)) => created.push(r.hash.clone()),
                _ => {}
            }
        }
        let total = self.scan.files.keys().cloned().collect();
        if let Some(paths) = self.too_many(Side::Here, deletes, &created, total) {
            return Err(Stop::Paused(Paused::DeleteHere(paths)));
        }
        // Lista musi być na dysku, zanim zaczniemy usuwać.
        Ok(self.save()?)
    }

    /// Czy usunięć, razem z niedawnymi, jest tyle, że trzeba zapytać.
    /// Zwraca te, które jeszcze czekają. Gdy nie trzeba pytać, zapamiętuje je.
    ///
    /// Przeniesienie to usunięcie i nowy plik o tej samej treści, więc się nie
    /// liczy, także gdy nowy plik pojawi się dopiero w kolejnym przebiegu.
    fn too_many(
        &mut self,
        side: Side,
        deletes: BTreeMap<SyncPath, Hash>,
        created: &[Hash],
        mut total: BTreeSet<SyncPath>,
    ) -> Option<BTreeSet<SyncPath>> {
        let now = now_ms();
        let before = self.state.deleted.get(&side).cloned().unwrap_or_default();
        let mut lost = before.clone();
        // Przywrócony plik nie jest już usunięty.
        lost.retain(|path, d| now.saturating_sub(d.at_ms) < RECENT_MS && !self.scan.files.contains_key(path));
        total.extend(lost.keys().cloned());
        lost.extend(deletes.iter().map(|(path, hash)| (path.clone(), Deleted { hash: hash.clone(), at_ms: now })));

        let mut moves: BTreeMap<&Hash, usize> = BTreeMap::new();
        for hash in created {
            *moves.entry(hash).or_default() += 1;
        }
        lost.retain(|_, d| match moves.get_mut(&d.hash).filter(|n| **n > 0) {
            Some(n) => {
                *n -= 1;
                false
            }
            None => true,
        });

        let content = total.iter().filter(|p| p.is_content()).count();
        let lost_content = lost.keys().filter(|p| p.is_content()).count();
        let many = lost.len() > MANY_DELETES && lost.len() * 4 > total.len();
        let everything = content > 0 && lost_content == content;
        if (many || everything) && deletes.keys().any(|p| lost.contains_key(p)) {
            let approved = match side {
                Side::Here => &self.approval.delete_here,
                Side::There => &self.approval.delete_there,
            };
            if !deletes.keys().all(|p| approved.contains(p)) {
                return Some(deletes.into_keys().collect());
            }
            // Po zgodzie liczymy od nowa.
            lost.clear();
        }
        if lost != before {
            self.set(Change::Deleted(side, lost));
        }
        None
    }

    // --- Porównanie wersji ---

    fn reconcile_all(&mut self) -> Step {
        let mut paths: Vec<(u8, SyncPath)> = self
            .state
            .files
            .iter()
            .filter(|(_, f)| !f.settled())
            .map(|(path, f)| match f.remote_blob() {
                // Najpierw tożsamość vaulta, potem usunięcia, które zwalniają nazwy.
                _ if path.as_str() == VAULT_TOML => (0, path.clone()),
                None => (1, path.clone()),
                Some(_) => (2, path.clone()),
            })
            .collect();
        paths.sort();
        let identity = vault_toml()?;
        for (_, path) in paths {
            self.check_cancel()?;
            if path != identity && self.local(&identity).is_none() {
                break;
            }
            if !self.scan.is_held(&path) {
                self.reconcile(&path)?;
            }
        }
        if self.local(&identity).is_none() {
            // Bez tego pliku następny przebieg nie rozpoznałby vaulta.
            let reason = self.report.problems.last().map_or("", |p| p.reason.as_str());
            return Err(SyncError::BadVault(format!("nie udało się pobrać vault.toml {reason}")).into());
        }
        Ok(())
    }

    fn reconcile(&mut self, path: &SyncPath) -> Step {
        let file = self.state.file(path);
        let (base, remote) = (file.base_blob().cloned(), file.remote_blob().cloned());
        let local = self.local(path);
        if path.as_str() == VAULT_TOML && remote.is_none() {
            self.problem(path, "na serwerze usunięto ustawienia vaulta");
            return Ok(());
        }
        if local == remote {
            return match &local {
                Some(blob) if !self.remember_base(path, blob)? => Ok(()),
                _ => self.settle(path),
            };
        }
        if remote == base {
            // Treść na serwerze się nie zmieniła. Lokalną zmianę wyślemy niżej.
            return self.settle(path);
        }
        match (local, remote) {
            (None, Some(remote)) => {
                // Usunięte tutaj, zmienione na serwerze: zmiana wraca.
                let ours = base.is_some() && !path.in_conflicts();
                if ours && !self.record_conflict(path, "deleted_here", "", &base, &None, &Some(remote.clone()))? {
                    return Ok(());
                }
                if self.make_room(path)? {
                    self.write(path, &remote, None)?;
                }
                Ok(())
            }
            (Some(local), None) if base.as_ref() == Some(&local) => self.remove(path, &local),
            (Some(local), None) => {
                // Usunięte na serwerze, zmienione tutaj: plik zostaje i wróci na serwer.
                if path.in_conflicts()
                    || self.record_conflict(path, "deleted_there", "", &base, &Some(local), &None)?
                {
                    self.settle(path)?;
                    self.save()?;
                    self.report.again = true;
                }
                Ok(())
            }
            (Some(local), Some(remote)) if base.as_ref() == Some(&local) => {
                self.write(path, &remote, Some(&local)).map(drop)
            }
            (Some(local), Some(remote)) => self.both_changed(path, base, local, remote),
            (None, None) => self.settle(path),
        }
    }

    fn both_changed(&mut self, path: &SyncPath, base: Option<Blob>, local: Blob, remote: Blob) -> Step {
        if path.in_conflicts() {
            // O kopii konfliktu nie tworzymy kolejnego konfliktu: zostają obie.
            return self.keep_both_copies(path, &local, &remote);
        }
        let new_file = base.is_none() && self.state.join == Join::Done && !path.has_fixed_name();
        if new_file {
            match self.same_object(path, &local, &remote)? {
                Some(false) => {
                    if self.move_aside(path)? {
                        self.write(path, &remote, None)?;
                    }
                    return Ok(());
                }
                Some(true) => {}
                None => return Ok(()),
            }
        }

        let mergeable = [Some(&local), Some(&remote), base.as_ref()]
            .into_iter()
            .flatten()
            .all(|b| is_mergeable(path, b.size));
        let reason = match base.as_ref().filter(|_| mergeable).map(|b| self.store.base(&b.hash)) {
            Some(Some(base_content)) => {
                let Some(local_content) = self.read_local(path, &local)? else {
                    return Ok(());
                };
                let Some(remote_content) = self.fetch(path, &remote)? else {
                    return Ok(());
                };
                match merge::merge(path, &base_content, &local_content, &remote_content) {
                    Merge::Merged(content) => {
                        // Nową wspólną bazą jest wersja z serwera.
                        self.store.put_base(&remote_content)?;
                        return self.write_merged(path, &content, &local);
                    }
                    Merge::Conflict(reason) => reason,
                }
            }
            Some(None) => "brakuje wspólnej wersji do porównania".into(),
            None if base.is_none() => "plik powstał osobno w dwóch miejscach".into(),
            None => "plików tego typu lub rozmiaru nie łączymy automatycznie".into(),
        };
        let recorded =
            self.record_conflict(path, "edited", &reason, &base, &Some(local.clone()), &Some(remote.clone()))?;
        if recorded && self.write(path, &remote, Some(&local))? {
            self.save()?;
        }
        Ok(())
    }

    fn write_merged(&mut self, path: &SyncPath, content: &[u8], local: &Blob) -> Step {
        let blob = blob_of(content);
        if blob != *local {
            let Some(staged) = self.stage_bytes(path, content)? else {
                return Ok(());
            };
            if !self.put(path, staged, Some(local))? {
                return Ok(());
            }
        }
        self.report.merged.insert(path.clone());
        self.settle(path)?;
        Ok(self.save()?)
    }

    /// Zapisuje na dysku wersję z serwera.
    fn write(&mut self, path: &SyncPath, remote: &Blob, expected: Option<&Blob>) -> Step<bool> {
        let Some(staged) = self.download(path, remote)? else {
            return Ok(false);
        };
        if !self.put(path, staged, expected)? {
            return Ok(false);
        }
        self.report.downloaded += 1;
        self.settle(path)?;
        Ok(true)
    }

    fn put(&mut self, path: &SyncPath, staged: Staged, expected: Option<&Blob>) -> Step<bool> {
        let blob = staged.blob.clone();
        let result = self.fs.put(path, staged, expected);
        let done = self.done(path, result)?;
        if done {
            self.set_local(path, Some(blob));
        }
        Ok(done)
    }

    fn remove(&mut self, path: &SyncPath, local: &Blob) -> Step {
        let result = self.fs.remove(path, local);
        if self.done(path, result)? {
            self.set_local(path, None);
            self.report.deleted_here += 1;
            self.settle(path)?;
        }
        Ok(())
    }

    fn rename(&mut self, from: &SyncPath, to: &SyncPath, blob: &Blob) -> Step<bool> {
        let result = self.fs.rename(from, to, blob);
        let done = self.done(from, result)?;
        if done {
            self.set_local(from, None);
            self.set_local(to, Some(blob.clone()));
        }
        Ok(done)
    }

    fn done(&mut self, path: &SyncPath, result: io::Result<Outcome>) -> Step<bool> {
        match result {
            Ok(Outcome::Done) => return Ok(true),
            Ok(Outcome::Changed) => self.report.again = true,
            Err(e) => self.file_error(path, e)?,
        }
        Ok(false)
    }

    /// Zapisuje treść z dysku jako bazową, jeśli przyda się do scalania.
    fn remember_base(&mut self, path: &SyncPath, blob: &Blob) -> Step<bool> {
        if !is_mergeable(path, blob.size) || self.store.base(&blob.hash).is_some() {
            return Ok(true);
        }
        match self.read_local(path, blob)? {
            Some(content) => {
                self.store.put_base(&content)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Czy obie wersje mają to samo `id`, czyli są tym samym obiektem.
    fn same_object(&mut self, path: &SyncPath, local: &Blob, remote: &Blob) -> Step<Option<bool>> {
        let small = is_mergeable(path, local.size) && is_mergeable(path, remote.size);
        if !small || !is_markdown(path) {
            return Ok(Some(false));
        }
        let Some(local) = self.read_local(path, local)? else {
            return Ok(None);
        };
        let Some(remote) = self.fetch(path, remote)? else {
            return Ok(None);
        };
        let id = |content: &[u8]| Some(frontmatter::parse(std::str::from_utf8(content).ok()?).ok()?.0.id);
        Ok(Some(id(&local).is_some_and(|l| Some(l) == id(&remote))))
    }

    // --- Nazwy ---

    /// Zwalnia miejsce na nowy plik `path`.
    fn make_room(&mut self, path: &SyncPath) -> Step<bool> {
        match self.names.clash(path) {
            // Folder o innej pisowni to ten sam folder (zob. `respell`).
            None | Some(Clash::Spelling(_)) => Ok(true),
            Some(Clash::Dir(dir)) => self.move_dir_aside(path, &dir),
            Some(Clash::File(other)) => {
                let on_server = self.state.files.get(&other).is_some_and(|f| f.remote_blob().is_some());
                if on_server || other.has_fixed_name() {
                    self.problem(path, format!("nazwa koliduje z plikiem {other}"));
                    return Ok(false);
                }
                self.move_aside(&other)
            }
        }
    }

    /// Nadaje wolną nazwę folderowi, w którego miejscu ma być plik `path`.
    /// Serwer nie dopuszcza obu naraz, więc folder jest jeszcze niewysłany.
    fn move_dir_aside(&mut self, path: &SyncPath, dir: &str) -> Step<bool> {
        let prefix = format!("{}/", path.key());
        let files: Vec<(SyncPath, Blob)> = self
            .scan
            .files
            .iter()
            .filter(|(p, _)| p.key().starts_with(&prefix))
            .map(|(p, b)| (p.clone(), b.clone()))
            .collect();
        let on_server = |p: &SyncPath| self.state.files.get(p).is_some_and(|f| f.remote_blob().is_some());
        let held = self.scan.held.iter().any(|k| k.starts_with(&prefix));
        let remote = self.remote_names();
        let target = (2..1000)
            .filter_map(|n| SyncPath::new(&format!("{dir}-{n}")).ok())
            .find(|t| !self.names.taken(t) && !remote.taken(t) && !self.scan.is_held(t));
        let Some(target) = target.filter(|_| !held && !files.iter().any(|(p, _)| on_server(p))) else {
            self.problem(path, format!("w miejscu pliku jest folder {dir}"));
            return Ok(false);
        };
        for (file, blob) in files {
            let Ok(name) = SyncPath::new(&format!("{target}{}", &file.as_str()[dir.len()..])) else {
                self.problem(&file, "za długa nazwa po zmianie nazwy folderu");
                return Ok(false);
            };
            if !self.rename(&file, &name, &blob)? {
                return Ok(false);
            }
            self.report.renamed.push((file, name));
        }
        Ok(true)
    }

    /// Nadaje niewysłanemu plikowi wolną nazwę. Linków nie zmienia.
    fn move_aside(&mut self, path: &SyncPath) -> Step<bool> {
        let Some(blob) = self.local(path) else {
            return Ok(true);
        };
        let remote = self.remote_names();
        let slugs: BTreeSet<String> = self
            .scan
            .files
            .keys()
            .chain(self.state.files.iter().filter(|(_, f)| f.remote_blob().is_some()).map(|(p, _)| p))
            .filter(|p| project(p) == project(path))
            .filter_map(slug)
            .collect();
        let mut attempts = 0;
        for n in 2..10_000 {
            let Some(name) = numbered(path, n) else { break };
            let free = !self.names.taken(&name)
                && !remote.taken(&name)
                && !self.scan.is_held(&name)
                && slug(&name).is_none_or(|s| !slugs.contains(&s));
            if !free {
                continue;
            }
            if self.rename(path, &name, &blob)? {
                self.report.renamed.push((path.clone(), name));
                return Ok(true);
            }
            // Zmienił się plik albo nazwę zajmuje coś, czego nie synchronizujemy.
            attempts += 1;
            if attempts == 5 {
                return Ok(false);
            }
        }
        self.problem(path, "nie udało się znaleźć wolnej nazwy");
        Ok(false)
    }

    fn find_ambiguous(&mut self) {
        let mut by_slug: BTreeMap<(Option<String>, String), Vec<&SyncPath>> = BTreeMap::new();
        for path in self.scan.files.keys() {
            if let (Some(project), Some(slug)) = (project(path), slug(path)) {
                by_slug.entry((Some(project.to_string()), slug)).or_default().push(path);
            }
        }
        for paths in by_slug.into_values().filter(|p| p.len() > 1) {
            if paths.iter().any(|p| self.arrived.contains(*p)) {
                self.report.ambiguous.extend(paths.into_iter().cloned());
            }
        }
    }

    // --- Konflikty ---

    /// Trwale zapisuje folder konfliktu z wersją lokalną i bazową. Dopiero po
    /// `true` wolno zmienić główny plik.
    ///
    /// Nazwa folderu zależy od treści, więc ponowienie po awarii nie tworzy
    /// drugiej kopii. `device_id` sprawia, że urządzenia sobie nie przeszkadzają.
    fn record_conflict(
        &mut self,
        path: &SyncPath,
        kind: &str,
        reason: &str,
        base: &Option<Blob>,
        local: &Option<Blob>,
        remote: &Option<Blob>,
    ) -> Step<bool> {
        let info = serde_json::json!({
            "format": 1,
            "path": path,
            "kind": kind,
            "reason": reason,
            "device_id": self.state.device_id,
            "base": base,
            "local": local,
            "remote": remote,
        });
        let mut info = serde_json::to_vec_pretty(&info).map_err(|e| protocol(&e.to_string()))?;
        info.push(b'\n');
        let base_content = base.as_ref().and_then(|b| self.store.base(&b.hash));

        for salt in 0u8..10 {
            let mut h = Hasher::new();
            for part in [self.state.device_id.as_str(), path.as_str()] {
                h.field(part.as_bytes());
            }
            for blob in [base, local, remote] {
                h.field(blob.as_ref().map_or("", |b| b.hash.as_str()).as_bytes());
            }
            h.field(&[salt]);
            let dir = format!("{CONFLICTS}/{}", &h.finish().as_str()[..16]);
            let file = |name: &str| conflict_file(&dir, name, path);
            let (Some(other), Some(old), Some(json)) =
                (file("other"), file("base"), SyncPath::new(&format!("{dir}/conflict.json")).ok())
            else {
                return Err(protocol("niepoprawna nazwa konfliktu"));
            };
            if self.scan.is_held(&json) {
                self.problem(path, "folder konfliktów jest niedostępny");
                return Ok(false);
            }
            // Ktoś zmienił zachowaną kopię: użyj nowego folderu.
            let local_copy = self.local(&other);
            if local_copy.is_some() && local_copy != *local {
                continue;
            }
            if let (Some(local), None) = (local, local_copy) {
                if !self.copy_local(path, &other, local)? {
                    return Ok(false);
                }
            }
            for (target, content) in [(old, base_content), (json, Some(info))] {
                let Some(content) = content.filter(|_| self.local(&target).is_none()) else {
                    continue;
                };
                let Some(staged) = self.stage_bytes(path, &content)? else {
                    return Ok(false);
                };
                if !self.put(&target, staged, None)? {
                    return Ok(false);
                }
            }
            self.report.conflicts.insert(path.clone());
            return Ok(true);
        }
        self.problem(path, "nie udało się zapisać kopii konfliktu");
        Ok(false)
    }

    fn copy_local(&mut self, from: &SyncPath, to: &SyncPath, blob: &Blob) -> Step<bool> {
        let copied = self.fs.open(from).and_then(|mut source| {
            self.fs.stage(blob, &mut |w| io::copy(&mut source, w).map(drop))
        });
        match copied {
            Ok(staged) => self.put(to, staged, None),
            Err(e) if matches!(e.kind(), ErrorKind::InvalidData | ErrorKind::NotFound) => {
                self.report.again = true;
                Ok(false)
            }
            Err(e) => {
                self.file_error(from, e)?;
                Ok(false)
            }
        }
    }

    /// Dwie wersje pliku w folderze konfliktów: lokalna dostaje nazwę ze skrótem.
    fn keep_both_copies(&mut self, path: &SyncPath, local: &Blob, remote: &Blob) -> Step {
        let (stem, ext) = path.stem_ext();
        let dot = if ext.is_empty() { "" } else { "." };
        let name = format!("{}/{stem}-{}{dot}{ext}", path.dir(), local.hash.short());
        let Ok(name) = SyncPath::new(&name) else {
            self.problem(path, "za długa nazwa kopii konfliktu");
            return Ok(());
        };
        let moved = if self.local(&name).as_ref() == Some(local) {
            let result = self.fs.remove(path, local);
            let done = self.done(path, result)?;
            if done {
                self.set_local(path, None);
            }
            done
        } else {
            self.rename(path, &name, local)?
        };
        if moved {
            self.write(path, remote, None)?;
        }
        Ok(())
    }

    // --- Wysyłanie ---

    /// Zapisuje lokalne zmiany w kolejce. Wywołujący musi ją potem utrwalić.
    fn queue_local_changes(&mut self) -> Step {
        let tracked = self.state.files.iter().filter(|(_, f)| f.base_blob().is_some()).map(|(p, _)| p);
        let paths: BTreeSet<SyncPath> = self.scan.files.keys().chain(tracked).cloned().collect();

        let mut deletes: Vec<(SyncPath, FileState)> = Vec::new();
        let mut writes: Vec<(SyncPath, FileState, Blob)> = Vec::new();
        for path in paths {
            let file = self.state.file(&path);
            let local = self.local(&path);
            if self.scan.is_held(&path) || !file.settled() || local.as_ref() == file.base_blob() {
                continue;
            }
            if let Some((_, reason)) = self.rejected.get(&path).filter(|(blob, _)| *blob == local) {
                let reason = reason.clone();
                self.problem(&path, reason);
                continue;
            }
            match local {
                Some(blob) => writes.push((path, file, blob)),
                // Pierwsze połączenie niczego nie usuwa.
                None if self.state.join == Join::Done && path.as_str() != VAULT_TOML => deletes.push((path, file)),
                None => {}
            }
        }

        let gone = deletes.iter().filter_map(|(p, f)| Some((p.clone(), f.base_blob()?.hash.clone()))).collect();
        let created: Vec<Hash> =
            writes.iter().filter(|(_, f, _)| f.base_blob().is_none()).map(|(_, _, b)| b.hash.clone()).collect();
        let total = self.state.files.iter().filter(|(_, f)| f.base_blob().is_some()).map(|(p, _)| p.clone()).collect();
        if let Some(paths) = self.too_many(Side::There, gone, &created, total) {
            return Err(Stop::Paused(Paused::DeleteThere(paths)));
        }

        // Usunięcia najpierw: zmiana wielkości liter w nazwie to usunięcie i nowy plik.
        for (path, file) in deletes {
            // Skan mógł ominąć plik przenoszony w tej samej chwili.
            match self.fs.open(&path) {
                Err(e) if e.kind() == ErrorKind::NotFound => self.queue(path, file, None),
                _ => self.report.again = true,
            }
        }
        for (path, file, blob) in writes {
            self.check_cancel()?;
            // Po przyjęciu to będzie baza, więc jej treść musi już być zapisana.
            if self.remember_base(&path, &blob)? {
                self.queue(path, file, Some(blob));
            }
        }
        Ok(())
    }

    fn queue(&mut self, path: SyncPath, file: FileState, blob: Option<Blob>) {
        let parent = file.remote.map(|r| r.version);
        self.set(Change::Queue(Op { op_id: Ulid::new().to_string(), path, parent, blob }));
    }

    /// Wysyła kolejkę, aż każda operacja ma wynik.
    fn flush(&mut self) -> Step {
        while !self.state.outbox.is_empty() {
            self.check_cancel()?;
            let batch: Vec<Op> = self.state.outbox.iter().take(BATCH).cloned().collect();
            let ready = self.upload(batch)?;
            let results = if ready.is_empty() { Vec::new() } else { self.remote.push(&self.state.tip, &ready)? };
            if results.len() != ready.len() {
                return Err(protocol("zła liczba wyników"));
            }
            for (op, result) in ready.iter().zip(results) {
                match result {
                    OpResult::Accepted { entry } => {
                        if entry.op != *op || entry.device_id != self.state.device_id {
                            return Err(protocol("potwierdzenie innej operacji"));
                        }
                        self.set(Change::Tip(entry.version.clone()));
                        self.record(op, entry.version, true);
                        match op.blob {
                            Some(_) => self.report.uploaded += 1,
                            None => self.report.deleted_there += 1,
                        }
                    }
                    OpResult::Stale | OpResult::MissingBlob => {
                        self.set(Change::Unqueue(op.op_id.clone()));
                        self.report.again = true;
                    }
                    OpResult::Rejected { reason } => self.reject(op, reason),
                }
            }
            self.save()?;
        }
        Ok(())
    }

    fn reject(&mut self, op: &Op, reason: String) {
        self.set(Change::Unqueue(op.op_id.clone()));
        self.problem(&op.path, &reason);
        self.rejected.insert(op.path.clone(), (op.blob.clone(), reason));
    }

    /// Wysyła brakujące treści i zwraca operacje gotowe do wysłania. Operacja,
    /// której treści nie ma już ani tu, ani na serwerze, nie mogła być
    /// przyjęta, więc można ją przygotować od nowa.
    fn upload(&mut self, batch: Vec<Op>) -> Step<Vec<Op>> {
        let mut blobs: Vec<Blob> = batch.iter().filter_map(|op| op.blob.clone()).collect();
        blobs.sort_by(|a, b| a.hash.cmp(&b.hash));
        blobs.dedup();
        let mut missing: BTreeSet<Hash> = match blobs.is_empty() {
            true => BTreeSet::new(),
            false => self.remote.missing_blobs(&blobs)?.into_iter().collect(),
        };
        let mut ready = Vec::new();
        for op in batch {
            let Some(blob) = op.blob.clone().filter(|b| missing.contains(&b.hash)) else {
                ready.push(op);
                continue;
            };
            self.check_cancel()?;
            let mut source = match self.fs.open(&op.path) {
                Ok(reader) => Watched { reader, error: None },
                Err(e) => {
                    self.drop_op(&op, e)?;
                    continue;
                }
            };
            let sent = self.remote.put_blob(&blob, &mut source);
            match (sent, source.error) {
                (Ok(()), None) => {
                    missing.remove(&blob.hash);
                    ready.push(op);
                }
                (_, Some(e)) => self.drop_op(&op, e)?,
                (Err(RemoteError::BlobMismatch), None) => self.drop_op(&op, ErrorKind::NotFound.into())?,
                (Err(RemoteError::BlobRejected(reason)), None) => self.reject(&op, reason),
                (Err(e), None) => return Err(e.into()),
            }
        }
        Ok(ready)
    }

    /// Pliku nie da się wysłać. `NotFound` = zmienił się, więc spróbujemy znowu.
    fn drop_op(&mut self, op: &Op, e: io::Error) -> Step {
        if e.kind() == ErrorKind::NotFound {
            self.set(Change::Unqueue(op.op_id.clone()));
            self.report.again = true;
        } else {
            self.reject(op, e.to_string());
        }
        Ok(())
    }
}

const DAMAGED: &str = "pobrana treść jest uszkodzona";

fn protocol(what: &str) -> Stop {
    Stop::Error(SyncError::Protocol(what.into()))
}

fn vault_toml() -> Step<SyncPath> {
    SyncPath::new(VAULT_TOML).map_err(|e| protocol(&e.to_string()))
}

fn blob_of(content: &[u8]) -> Blob {
    Blob { hash: Hash::of(content), size: content.len() as u64 }
}

/// `id` z treści `vault.toml`.
pub fn vault_id(content: &[u8]) -> Option<String> {
    let table: toml::Table = std::str::from_utf8(content).ok()?.parse().ok()?;
    Some(table.get("id")?.as_str()?.to_string())
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn is_markdown(path: &SyncPath) -> bool {
    path.stem_ext().1.eq_ignore_ascii_case("md")
}

/// Folder projektu (`projects/<nazwa>`), w którym nazwy notatek są wspólne.
fn project(path: &SyncPath) -> Option<&str> {
    let rest = path.as_str().strip_prefix("projects/")?;
    Some(&rest[..rest.find('/')?])
}

/// Nazwa, po której linkuje się do notatki.
fn slug(path: &SyncPath) -> Option<String> {
    let linkable = is_markdown(path) && path.is_content() && !path.has_fixed_name();
    linkable.then(|| path.stem_ext().0.to_lowercase())
}

/// `notatka.md` → `notatka-2.md`, `Plan.canvas` → `Plan 2.canvas`.
fn numbered(path: &SyncPath, n: usize) -> Option<SyncPath> {
    let (stem, ext) = path.stem_ext();
    let separator = if ext.eq_ignore_ascii_case("canvas") { ' ' } else { '-' };
    let mut end = format!("{separator}{n}");
    if !ext.is_empty() {
        end = format!("{end}.{ext}");
    }
    let mut cut = stem.len().min(255usize.checked_sub(end.len())?);
    while !stem.is_char_boundary(cut) {
        cut -= 1;
    }
    SyncPath::new(&format!("{}/{}{end}", path.dir(), &stem[..cut])).ok()
}

/// Plik w folderze konfliktu z rozszerzeniem oryginału, jeśli jest zwyczajne.
fn conflict_file(dir: &str, name: &str, original: &SyncPath) -> Option<SyncPath> {
    let ext = original.stem_ext().1;
    let usual = !ext.is_empty() && ext.len() <= 16 && ext.chars().all(|c| c.is_ascii_alphanumeric());
    let name = if usual { format!("{dir}/{name}.{ext}") } else { format!("{dir}/{name}") };
    SyncPath::new(&name).ok()
}

/// Bufor w pamięci, który nie przyjmie więcej, niż zapowiedziano.
struct Capped {
    content: Vec<u8>,
    max: u64,
    over: bool,
}

impl Write for Capped {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if (self.content.len() + buf.len()) as u64 > self.max {
            self.over = true;
            return Err(ErrorKind::InvalidData.into());
        }
        self.content.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Zapamiętuje błąd odczytu pliku, żeby nie pomylić go z błędem sieci.
struct Watched {
    reader: Box<dyn Read>,
    error: Option<io::Error>,
}

impl Read for Watched {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buf).map_err(|e| {
            let copy = io::Error::new(e.kind(), e.to_string());
            if e.kind() != ErrorKind::Interrupted {
                self.error = Some(e);
            }
            copy
        })
    }
}

/// To samo dla zapisu.
struct WatchedWrite<'a> {
    out: &'a mut dyn Write,
    error: Option<io::Error>,
}

impl Write for WatchedWrite<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.out.write(buf).map_err(|e| {
            let copy = io::Error::new(e.kind(), e.to_string());
            if e.kind() != ErrorKind::Interrupted {
                self.error = Some(e);
            }
            copy
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}
