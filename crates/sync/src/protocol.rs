//! Typy wymieniane z serwerem i zasady dziennika vaulta.

use crate::hash::{Hash, Hasher};
use crate::path::SyncPath;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

/// Miejsce w dzienniku vaulta.
///
/// Sam numer nie wystarcza: po odtworzeniu serwera ze starszej kopii ten sam
/// `seq` może oznaczać inny wpis. `chain` zależy od całej wcześniejszej historii.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub seq: u64,
    pub chain: Hash,
}

impl Version {
    /// Początek dziennika, inny dla każdego vaulta.
    pub fn genesis(vault_id: &str) -> Self {
        let mut h = Hasher::new();
        h.field(b"titanium-sync/1");
        h.field(vault_id.as_bytes());
        Self { seq: 0, chain: h.finish() }
    }
}

/// Treść pliku: skrót i rozmiar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    pub hash: Hash,
    pub size: u64,
}

/// Zmiana jednej ścieżki, którą urządzenie chce dopisać do dziennika.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Op {
    /// Stały przy ponawianiu: ta sama operacja nie wykona się dwa razy.
    pub op_id: String,
    pub path: SyncPath,
    /// Wersja ścieżki, od której zaczęto zmianę. `None` = ścieżki nigdy nie było.
    pub parent: Option<Version>,
    /// Nowa treść. `None` = usunięcie.
    pub blob: Option<Blob>,
}

/// Wpis w dzienniku.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub op: Op,
    pub device_id: String,
    /// Czas serwera (ms od 1970). Tylko informacja: o kolejności decyduje `seq`.
    pub time_ms: i64,
    pub version: Version,
}

impl Entry {
    /// Dopisuje operację za wpisem `previous`.
    pub fn next(previous: &Version, op: Op, device_id: &str, time_ms: i64) -> Self {
        let seq = previous.seq + 1;
        let chain = chain(&previous.chain, seq, &op, device_id, time_ms);
        Self { op, device_id: device_id.to_string(), time_ms, version: Version { seq, chain } }
    }

    /// Czy wpis jest dokładnie następny po `previous`.
    pub fn follows(&self, previous: &Version) -> bool {
        previous.seq.checked_add(1) == Some(self.version.seq)
            && self.version.chain
                == chain(&previous.chain, self.version.seq, &self.op, &self.device_id, self.time_ms)
    }
}

/// Skrót wpisu i całej wcześniejszej historii. Zmiana kolejności lub zestawu
/// pól wymaga nowej wersji protokołu.
fn chain(previous: &Hash, seq: u64, op: &Op, device_id: &str, time_ms: i64) -> Hash {
    let mut h = Hasher::new();
    h.field(previous.as_str().as_bytes());
    h.field(&seq.to_be_bytes());
    h.field(op.op_id.as_bytes());
    h.field(op.path.as_str().as_bytes());
    match &op.parent {
        Some(v) => {
            h.field(&v.seq.to_be_bytes());
            h.field(v.chain.as_str().as_bytes());
        }
        None => h.field(b""),
    }
    match &op.blob {
        Some(b) => {
            h.field(b.hash.as_str().as_bytes());
            h.field(&b.size.to_be_bytes());
        }
        None => h.field(b""),
    }
    h.field(device_id.as_bytes());
    h.field(&time_ms.to_be_bytes());
    h.finish()
}

/// Strona zmian po kursorze.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    pub entries: Vec<Entry>,
    /// Są kolejne strony.
    pub more: bool,
}

/// Wynik jednej operacji.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum OpResult {
    /// Zapisana trwale. Powtórzona operacja dostaje swój pierwotny wpis.
    Accepted { entry: Entry },
    /// Ścieżka ma już inną wersję: pobierz zmiany i porównaj jeszcze raz.
    Stale,
    /// Serwer nie ma treści o tym skrócie.
    MissingBlob,
    /// Operacji nie da się przyjąć (np. kolizja nazw, plik za duży).
    Rejected { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoteError {
    #[error("brak połączenia z serwerem: {0}")]
    Offline(String),
    /// Serwer nie zna historii tego urządzenia (np. odtworzono go z kopii).
    #[error("historia na serwerze jest inna niż na tym urządzeniu")]
    HistoryMismatch,
    /// Wysłana treść nie zgadza się ze skrótem: plik zmienił się w trakcie.
    #[error("treść nie zgadza się ze skrótem")]
    BlobMismatch,
    /// Serwer nie przyjmie tej treści (np. jest za duża). Inne mogą przejść.
    #[error("serwer odrzucił treść: {0}")]
    BlobRejected(String),
    #[error("serwer nie ma treści {0}")]
    BlobNotFound(Hash),
    /// Przyczyna, której ponowienie nie naprawi (uprawnienia, wersja API).
    #[error("serwer odmówił: {0}")]
    Refused(String),
}

pub type RemoteResult<T> = Result<T, RemoteError>;

/// Serwer widziany przez jeden vault i jedno urządzenie.
pub trait Remote {
    /// Zmiany po `cursor`. Zwraca `HistoryMismatch`, jeśli dziennik nie
    /// zawiera dokładnie `cursor` i `tip` (najnowszej wersji znanej urządzeniu).
    fn changes(&mut self, cursor: &Version, tip: &Version) -> RemoteResult<Changes>;

    /// Których z tych treści serwer nie ma.
    fn missing_blobs(&mut self, blobs: &[Blob]) -> RemoteResult<Vec<Hash>>;

    /// Wysyła treść strumieniowo. Serwer sam liczy skrót i rozmiar.
    fn put_blob(&mut self, blob: &Blob, content: &mut dyn Read) -> RemoteResult<()>;

    /// Pobiera treść strumieniowo. Wywołujący musi sprawdzić jej skrót.
    /// Po błędzie zapisu do `out` przerywa i zwraca dowolny błąd.
    fn get_blob(&mut self, hash: &Hash, out: &mut dyn Write) -> RemoteResult<()>;

    /// Dopisuje operacje po kolei. Każda ma osobny wynik, w tej samej kolejności.
    /// Powtórzone `op_id` sprawdza się przed wersją ścieżki. Jak w `changes`,
    /// nieznany `tip` to `HistoryMismatch`: serwer mogli odtworzyć z kopii
    /// już po pobraniu zmian.
    fn push(&mut self, tip: &Version, ops: &[Op]) -> RemoteResult<Vec<OpResult>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(id: &str) -> Op {
        Op {
            op_id: id.into(),
            path: SyncPath::new("inbox/a.md").unwrap(),
            parent: None,
            blob: Some(Blob { hash: Hash::of(b"x"), size: 1 }),
        }
    }

    #[test]
    fn chain_covers_history_and_every_field() {
        let start = Version::genesis("V");
        assert_ne!(start, Version::genesis("W"));
        let a = Entry::next(&start, op("1"), "mac", 5);
        let b = Entry::next(&a.version, op("2"), "mac", 6);
        assert!(a.follows(&start) && b.follows(&a.version) && !b.follows(&start));

        let mut changed = vec![b.clone(); 6];
        changed[0].op.op_id = "x".into();
        changed[1].op.path = SyncPath::new("inbox/b.md").unwrap();
        changed[2].op.parent = Some(a.version.clone());
        changed[3].op.blob = None;
        changed[4].device_id = "win".into();
        changed[5].time_ms += 1;
        assert!(changed.iter().all(|e| !e.follows(&a.version)));

        // Ten sam seq po innej historii to inna wersja.
        let other = Entry::next(&start, op("9"), "mac", 5);
        assert_eq!(other.version.seq, a.version.seq);
        assert_ne!(other.version.chain, a.version.chain);
        assert!(!b.follows(&other.version));
    }
}
