//! Stan synchronizacji jednego vaulta na jednym urządzeniu.
//!
//! Leży w danych aplikacji, nigdy w vaulcie. Zmienia się tylko przez
//! [`Change`], a każda paczka zmian jest zapisywana w całości albo wcale.

use crate::hash::Hash;
use crate::path::SyncPath;
use crate::protocol::{Blob, Op, Version};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Wersja ścieżki. Brak treści = usunięta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rev {
    pub version: Version,
    pub blob: Option<Blob>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileState {
    /// Ostatnia wersja wspólna dla dysku i serwera.
    pub base: Option<Rev>,
    /// Najnowsza znana wersja z serwera, także jeszcze niezapisana na dysku.
    pub remote: Option<Rev>,
}

impl FileState {
    pub fn base_blob(&self) -> Option<&Blob> {
        self.base.as_ref()?.blob.as_ref()
    }

    pub fn remote_blob(&self) -> Option<&Blob> {
        self.remote.as_ref()?.blob.as_ref()
    }

    /// Wszystkie zmiany z serwera są już uwzględnione na dysku.
    pub fn settled(&self) -> bool {
        self.base == self.remote
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinKind {
    /// Serwer jest pusty.
    Upload,
    /// Na tym urządzeniu nie ma jeszcze danych.
    Download,
    /// Dane są po obu stronach.
    Merge,
}

/// Pierwsze połączenie. Dopóki się nie skończy, niczego nie usuwa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Join {
    /// Czeka na zgodę użytkownika.
    Pending,
    Running(JoinKind),
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// Usunięcia z serwera na tym urządzeniu.
    Here,
    /// Usunięcia wysłane na serwer.
    There,
}

/// Niedawne usunięcie bez pytania. Dzięki nim duże usuwanie
/// podzielone na wiele przebiegów też wymaga zgody.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deleted {
    pub hash: Hash,
    pub at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub vault_id: String,
    pub device_id: String,
    /// Do tego miejsca dziennik serwera jest w `files`.
    pub cursor: Version,
    /// Najnowsza wersja, jaką serwer pokazał temu urządzeniu. Może być
    /// dalej niż `cursor`, bo tak serwer potwierdza wysłane zmiany.
    pub tip: Version,
    pub join: Join,
    pub files: BTreeMap<SyncPath, FileState>,
    /// Operacje zapisane przed wysłaniem. Wynik może być jeszcze nieznany.
    pub outbox: Vec<Op>,
    #[serde(default)]
    pub deleted: BTreeMap<Side, BTreeMap<SyncPath, Deleted>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Join(Join),
    Cursor(Version),
    Tip(Version),
    File(SyncPath, FileState),
    Queue(Op),
    /// Operacja ma już wynik albo trzeba ją przygotować od nowa.
    Unqueue(String),
    /// Cała nowa lista niedawnych usunięć.
    Deleted(Side, BTreeMap<SyncPath, Deleted>),
}

impl State {
    /// Stan przed pierwszym połączeniem. Tak samo wygląda po rozjechaniu
    /// historii z serwerem, więc ponowne połączenie niczego nie usuwa.
    pub fn new(vault_id: &str, device_id: &str) -> Self {
        let start = Version::genesis(vault_id);
        Self {
            vault_id: vault_id.into(),
            device_id: device_id.into(),
            cursor: start.clone(),
            tip: start,
            join: Join::Pending,
            files: BTreeMap::new(),
            outbox: Vec::new(),
            deleted: BTreeMap::new(),
        }
    }

    pub fn apply(&mut self, change: Change) {
        match change {
            Change::Join(join) => self.join = join,
            Change::Cursor(v) => {
                if v.seq > self.tip.seq {
                    self.tip = v.clone();
                }
                self.cursor = v;
            }
            Change::Tip(v) => {
                if v.seq > self.tip.seq {
                    self.tip = v;
                }
            }
            Change::File(path, file) => drop(self.files.insert(path, file)),
            Change::Queue(op) => self.outbox.push(op),
            Change::Unqueue(id) => self.outbox.retain(|op| op.op_id != id),
            Change::Deleted(side, deleted) => drop(self.deleted.insert(side, deleted)),
        }
    }

    pub fn file(&self, path: &SyncPath) -> FileState {
        self.files.get(path).cloned().unwrap_or_default()
    }

    /// Treści bazowe, których nie wolno usunąć.
    pub fn needed_bases(&self) -> BTreeSet<Hash> {
        let bases = self.files.values().filter_map(FileState::base_blob);
        let queued = self.outbox.iter().filter_map(|op| op.blob.as_ref());
        bases.chain(queued).map(|b| b.hash.clone()).collect()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("stan synchronizacji jest uszkodzony: {0}")]
    Corrupted(String),
    #[error("inny proces synchronizuje już ten vault")]
    Locked,
    #[error("nie można zapisać stanu synchronizacji: {0}")]
    Io(#[from] std::io::Error),
}

pub type StateResult<T> = Result<T, StateError>;

/// Trwałe miejsce na [`State`] i treści bazowe. Każda metoda kończy się
/// dopiero, gdy dane są bezpieczne na dysku.
pub trait StateStore {
    /// Wczytuje stan z dysku. `None` = vault nie był jeszcze łączony.
    fn load(&mut self) -> StateResult<Option<State>>;

    /// Zapisuje cały stan od nowa.
    fn save(&mut self, state: &State) -> StateResult<()>;

    /// Dopisuje paczkę zmian: po awarii jest cała albo jej nie ma.
    fn append(&mut self, changes: &[Change]) -> StateResult<()>;

    /// Dziennik zmian jest długi: warto wywołać `save`.
    fn is_long(&self) -> bool;

    /// Zapisuje treść bazową. Jej skrótu można potem użyć w stanie.
    fn put_base(&mut self, content: &[u8]) -> StateResult<()>;

    /// Treść bazowa albo `None`, gdy jej brakuje lub jest uszkodzona.
    fn base(&mut self, hash: &Hash) -> Option<Vec<u8>>;

    /// Usuwa treści bazowe spoza `keep`.
    fn retain_bases(&mut self, keep: &BTreeSet<Hash>) -> StateResult<()>;
}
