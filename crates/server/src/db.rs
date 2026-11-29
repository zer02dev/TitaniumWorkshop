//! Baza serwera: dzienniki vaultów, urządzenia i zdarzenia.
//!
//! Każda zmiana to jedna transakcja z pełną trwałością: odpowiedź wysyłamy
//! dopiero, gdy dane są bezpieczne na dysku. Uprawnienia sprawdzamy w tej
//! samej transakcji, więc odłączone urządzenie niczego już nie dopisze.

use crate::error::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use titanium_sync::api::*;
use titanium_sync::names::Names;
use titanium_sync::path::VAULT_TOML;
use titanium_sync::protocol::{Blob, Changes, Entry, Op, OpResult, Version};
use titanium_sync::{Hash, SyncPath};
use ulid::Ulid;

const SCHEMA: i64 = 1;
/// Wpisy na jednej stronie zmian i historii.
const PAGE: usize = 500;
const PAIRING_TTL_MS: i64 = 10 * 60 * 1000;
const MAX_ATTEMPTS: i64 = 5;
const MAX_EVENTS: i64 = 50_000;
/// Jak często zapisujemy czas ostatniego połączenia.
const SEEN_EVERY_MS: i64 = 60 * 1000;

const CREATE: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
CREATE TABLE vaults (id TEXT PRIMARY KEY, name TEXT NOT NULL, created_ms INTEGER NOT NULL) STRICT;
CREATE TABLE devices (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('admin', 'member')),
    token_hash TEXT UNIQUE,
    created_ms INTEGER NOT NULL,
    last_seen_ms INTEGER,
    revoked_ms INTEGER,
    CHECK ((token_hash IS NULL) = (revoked_ms IS NOT NULL))
) STRICT;
CREATE TABLE device_vaults (
    device_id TEXT NOT NULL REFERENCES devices (id),
    vault_id TEXT NOT NULL REFERENCES vaults (id),
    PRIMARY KEY (device_id, vault_id)
) STRICT;
CREATE TABLE pairings (
    id TEXT PRIMARY KEY,
    secret_hash TEXT NOT NULL,
    role TEXT NOT NULL,
    vaults TEXT NOT NULL,
    expires_ms INTEGER NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    created_by TEXT REFERENCES devices (id),
    device_id TEXT REFERENCES devices (id)
) STRICT;
CREATE TABLE entries (
    vault_id TEXT NOT NULL REFERENCES vaults (id),
    seq INTEGER NOT NULL,
    chain TEXT NOT NULL,
    op_id TEXT NOT NULL,
    path TEXT NOT NULL,
    parent_seq INTEGER,
    parent_chain TEXT,
    hash TEXT,
    size INTEGER,
    device_id TEXT NOT NULL REFERENCES devices (id),
    time_ms INTEGER NOT NULL,
    PRIMARY KEY (vault_id, seq),
    UNIQUE (vault_id, op_id)
) STRICT;
CREATE INDEX entries_by_path ON entries (vault_id, path, seq);
CREATE TABLE current (
    vault_id TEXT NOT NULL,
    path TEXT NOT NULL,
    seq INTEGER NOT NULL,
    PRIMARY KEY (vault_id, path),
    FOREIGN KEY (vault_id, seq) REFERENCES entries (vault_id, seq)
) STRICT;
CREATE TABLE mirror (
    vault_id TEXT NOT NULL,
    path TEXT NOT NULL,
    hash TEXT NOT NULL,
    size INTEGER NOT NULL,
    PRIMARY KEY (vault_id, path)
) STRICT;
CREATE TABLE events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    time_ms INTEGER NOT NULL,
    kind TEXT NOT NULL,
    device_id TEXT,
    detail TEXT NOT NULL
) STRICT;
";

const ENTRY: &str = "e.seq, e.chain, e.op_id, e.path, e.parent_seq, e.parent_chain, e.hash, e.size, e.device_id, e.time_ms";

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Losowy sekret jako tekst szesnastkowy.
pub fn random_hex<const N: usize>() -> Result<String> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|e| Error::Internal(format!("liczby losowe: {e}")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Plik, którego czytelną kopię trzeba odświeżyć.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirrorTask {
    pub path: SyncPath,
    /// Co ma być w kopii (brak = nic).
    pub wanted: Option<Blob>,
    /// Co ostatnio tam zapisaliśmy.
    pub written: Option<Blob>,
}

/// Czy treść jest gotowa do użycia w operacji.
pub enum Content {
    Ready,
    Missing,
    Rejected(String),
}

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    /// Otwiera bazę albo tworzy nową.
    pub fn open(path: &Path) -> Result<Self> {
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(10))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        // Na macOS zwykły fsync nie wymusza zapisu na nośnik.
        conn.pragma_update(None, "fullfsync", "ON")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        match schema(&tx)? {
            0 => {
                tx.execute_batch(CREATE)?;
                set_meta(&tx, "server_id", &Ulid::new().to_string())?;
                tx.pragma_update(None, "user_version", SCHEMA)?;
            }
            SCHEMA => {}
            other => return Err(Error::Internal(format!("baza ma nieznaną wersję {other}"))),
        }
        tx.commit()?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        // Przerwana transakcja sama się wycofuje, więc po panice połączenie jest sprawne.
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    /// Odczyt z jednego, spójnego momentu.
    fn read<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        f(&tx)
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        self.read(|tx| get_meta(tx, key))
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.write(|tx| set_meta(tx, key, value))
    }

    /// Przenosi dane z WAL do głównego pliku przed zamknięciem.
    pub fn checkpoint(&self) -> Result<()> {
        Ok(self.conn().query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?)
    }

    // --- Zdarzenia ---

    pub fn add_event(&self, kind: &str, detail: &str) -> Result<()> {
        self.write(|tx| event(tx, now_ms(), kind, None, detail))
    }

    pub fn events(&self, admin: &str, before: Option<i64>) -> Result<Vec<EventInfo>> {
        self.read(|tx| {
            check_admin(tx, admin)?;
            let mut stmt = tx.prepare(
                "SELECT v.id, v.time_ms, v.kind, v.device_id, d.name, v.detail
                 FROM events v LEFT JOIN devices d ON d.id = v.device_id
                 WHERE v.id < ?1 ORDER BY v.id DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![before.unwrap_or(i64::MAX), PAGE as i64], |r| {
                Ok(EventInfo {
                    id: r.get(0)?,
                    time_ms: r.get(1)?,
                    kind: r.get(2)?,
                    device_id: r.get(3)?,
                    device_name: r.get(4)?,
                    detail: r.get(5)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    // --- Urządzenia i parowanie ---

    /// Rozpoznaje urządzenie po skrócie tokenu.
    pub fn authenticate(&self, token: &Hash, now: i64) -> Result<Me> {
        let (me, seen) = self.read(|tx| {
            tx.query_row(
                "SELECT id, name, role, last_seen_ms FROM devices WHERE token_hash = ?1 AND revoked_ms IS NULL",
                [token.as_str()],
                |r| Ok((Me { device_id: r.get(0)?, name: r.get(1)?, role: role(r, 2)? }, r.get::<_, Option<i64>>(3)?)),
            )
            .optional()?
            .ok_or_else(unauthorized)
        })?;
        if seen.is_none_or(|s| (now - s).abs() > SEEN_EVERY_MS) {
            self.write(|tx| {
                tx.execute("UPDATE devices SET last_seen_ms = ?2 WHERE id = ?1", params![me.device_id, now])?;
                Ok(())
            })?;
        }
        Ok(me)
    }

    /// Tworzy jednorazowy kod. `admin` = `None` tylko dla polecenia
    /// uruchomionego na serwerze.
    pub fn create_pairing(&self, admin: Option<&str>, request: &CreatePairing, now: i64) -> Result<Pairing> {
        let (code_id, secret) = (Ulid::new().to_string(), random_hex::<20>()?);
        let expires_ms = now + PAIRING_TTL_MS;
        self.write(|tx| {
            if let Some(admin) = admin {
                check_admin(tx, admin)?;
            }
            let vaults = check_vaults(tx, request.role, &request.vaults)?;
            tx.execute("DELETE FROM pairings WHERE expires_ms <= ?1", [now])?;
            let vaults = serde_json::to_string(&vaults).map_err(|e| Error::Internal(e.to_string()))?;
            tx.execute(
                "INSERT INTO pairings (id, secret_hash, role, vaults, expires_ms, created_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![code_id, hash(&secret), role_name(request.role), vaults, expires_ms, admin],
            )?;
            event(tx, now, "pairing_created", admin, role_name(request.role))
        })?;
        Ok(Pairing { code_id, secret, expires_ms })
    }

    /// Zamienia kod na urządzenie. Powtórzenie z tym samym tokenem zwraca to
    /// samo urządzenie, bo odpowiedź mogła nie dotrzeć.
    pub fn pair(&self, request: &PairRequest, now: i64) -> Result<Me> {
        let name = clean_name(&request.device_name)?;
        let invalid = || Error::api(ErrorCode::InvalidCode, "kod jest niepoprawny, użyty albo wygasł");
        // Wynik jest w środku, bo licznik prób trzeba zapisać także przy złym kodzie.
        self.write(|tx| {
            let found = tx
                .query_row(
                    "SELECT secret_hash, role, vaults, attempts, device_id FROM pairings
                     WHERE id = ?1 AND expires_ms > ?2",
                    params![request.code_id, now],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            role(r, 1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, i64>(3)?,
                            r.get::<_, Option<String>>(4)?,
                        ))
                    },
                )
                .optional()?;
            let Some((secret, role, vaults, attempts, device)) = found.filter(|f| f.3 < MAX_ATTEMPTS) else {
                return Ok(Err(invalid()));
            };
            if secret != hash(&request.secret) {
                tx.execute("UPDATE pairings SET attempts = ?2 WHERE id = ?1", params![request.code_id, attempts + 1])?;
                event(tx, now, "pairing_failed", None, "zły sekret")?;
                return Ok(Err(invalid()));
            }
            if let Some(id) = device {
                let same = tx
                    .query_row(
                        "SELECT name, role FROM devices WHERE id = ?1 AND token_hash = ?2",
                        params![id, request.token_hash.as_str()],
                        |r| Ok(Me { device_id: id.clone(), name: r.get(0)?, role: self::role(r, 1)? }),
                    )
                    .optional()?;
                return Ok(same.ok_or_else(invalid));
            }
            let reused: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM devices WHERE token_hash = ?1)",
                [request.token_hash.as_str()],
                |r| r.get(0),
            )?;
            if reused {
                return Ok(Err(Error::bad("token jest już używany")));
            }
            let vaults: Vec<String> =
                serde_json::from_str(&vaults).map_err(|e| Error::Internal(format!("kod parowania: {e}")))?;
            let id = Ulid::new().to_string();
            tx.execute(
                "INSERT INTO devices (id, name, role, token_hash, created_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, name, role_name(role), request.token_hash.as_str(), now],
            )?;
            set_device_vaults(tx, &id, &vaults)?;
            tx.execute("UPDATE pairings SET device_id = ?2 WHERE id = ?1", params![request.code_id, id])?;
            event(tx, now, "device_paired", Some(&id), role_name(role))?;
            Ok(Ok(Me { device_id: id, name, role }))
        })?
    }

    pub fn devices(&self, admin: &str) -> Result<Vec<DeviceInfo>> {
        self.read(|tx| {
            check_admin(tx, admin)?;
            let mut stmt = tx.prepare("SELECT id FROM devices ORDER BY revoked_ms IS NOT NULL, created_ms, id")?;
            let ids: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            ids.iter().map(|id| device(tx, id)).collect()
        })
    }

    pub fn update_device(&self, admin: &str, id: &str, change: &UpdateDevice, now: i64) -> Result<DeviceInfo> {
        self.write(|tx| {
            check_admin(tx, admin)?;
            let old = device(tx, id)?;
            if old.revoked_ms.is_some() {
                return Err(Error::bad("urządzenie jest odłączone"));
            }
            let name = change.name.as_deref().map_or(Ok(old.name.clone()), clean_name)?;
            let role = change.role.unwrap_or(old.role);
            let vaults = check_vaults(tx, role, change.vaults.as_ref().unwrap_or(&old.vaults))?;
            tx.execute("UPDATE devices SET name = ?2, role = ?3 WHERE id = ?1", params![id, name, role_name(role)])?;
            set_device_vaults(tx, id, &vaults)?;
            if old.role == Role::Admin && role != Role::Admin {
                after_admin_lost(tx, id)?;
            }
            event(tx, now, "device_updated", Some(admin), &format!("{id} {}", role_name(role)))?;
            device(tx, id)
        })
    }

    /// Odłącza urządzenie. Powtórzenie niczego nie zmienia.
    pub fn revoke_device(&self, admin: &str, id: &str, now: i64) -> Result<()> {
        self.write(|tx| {
            check_admin(tx, admin)?;
            let old = device(tx, id)?;
            if old.revoked_ms.is_some() {
                return Ok(());
            }
            tx.execute("UPDATE devices SET token_hash = NULL, revoked_ms = ?2 WHERE id = ?1", params![id, now])?;
            if old.role == Role::Admin {
                after_admin_lost(tx, id)?;
            }
            event(tx, now, "device_revoked", Some(admin), id)
        })
    }

    /// Po odtworzeniu z kopii: wszystkie urządzenia trzeba sparować od nowa.
    pub fn revoke_everything(&self, now: i64) -> Result<()> {
        self.write(|tx| {
            tx.execute("UPDATE devices SET token_hash = NULL, revoked_ms = ?1 WHERE revoked_ms IS NULL", [now])?;
            tx.execute("DELETE FROM pairings", [])?;
            event(tx, now, "server_restored", None, "odłączono wszystkie urządzenia")
        })
    }

    // --- Vaulty ---

    /// Tworzy vault. Powtórzenie zwraca istniejący.
    pub fn create_vault(&self, admin: &str, request: &CreateVault, now: i64) -> Result<VaultInfo> {
        if !valid_vault_id(&request.id) {
            return Err(Error::bad("niepoprawny identyfikator vaulta"));
        }
        let name = clean_name(&request.name)?;
        self.write(|tx| {
            check_admin(tx, admin)?;
            // Foldery o nazwach różniących się wielkością liter mogłyby się nałożyć.
            let clash: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM vaults WHERE id <> ?1 AND lower(id) = lower(?1))",
                [&request.id],
                |r| r.get(0),
            )?;
            if clash {
                return Err(Error::bad("podobny identyfikator vaulta już istnieje"));
            }
            let added = tx.execute(
                "INSERT INTO vaults (id, name, created_ms) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
                params![request.id, name, now],
            )?;
            if added > 0 {
                event(tx, now, "vault_created", Some(admin), &request.id)?;
            }
            vault(tx, &request.id)
        })
    }

    /// Vaulty dostępne dla urządzenia.
    pub fn vaults(&self, device: &str) -> Result<Vec<VaultInfo>> {
        self.read(|tx| {
            let ids = vault_ids(tx)?;
            let mut out = Vec::new();
            for id in ids {
                match check_access(tx, device, &id) {
                    Ok(()) => out.push(vault(tx, &id)?),
                    Err(e) if e.code() == ErrorCode::Forbidden => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(out)
        })
    }

    pub fn vault_ids(&self) -> Result<Vec<String>> {
        self.read(vault_ids)
    }

    pub fn check_admin(&self, device: &str) -> Result<()> {
        self.read(|tx| check_admin(tx, device))
    }

    pub fn check_access(&self, device: &str, vault: &str) -> Result<()> {
        self.read(|tx| check_access(tx, device, vault))
    }

    // --- Dziennik ---

    pub fn changes(&self, device: &str, vault: &str, cursor: &Version, tip: &Version) -> Result<Changes> {
        self.read(|tx| {
            check_access(tx, device, vault)?;
            check_known(tx, vault, cursor)?;
            check_known(tx, vault, tip)?;
            let mut entries = entries(
                tx,
                &format!("SELECT {ENTRY} FROM entries e WHERE e.vault_id = ?1 AND e.seq > ?2 ORDER BY e.seq LIMIT ?3"),
                params![vault, cursor.seq as i64, PAGE as i64 + 1],
            )?;
            let more = entries.len() > PAGE;
            entries.truncate(PAGE);
            Ok(Changes { entries, more })
        })
    }

    /// Dopisuje operacje. Wszystkie wyniki są trwałe, zanim je zwrócimy.
    pub fn push(
        &self,
        device: &str,
        vault: &str,
        request: &PushRequest,
        now: i64,
        content: &dyn Fn(&Op) -> Result<Content>,
    ) -> Result<Vec<OpResult>> {
        if request.ops.len() > MAX_ITEMS {
            return Err(Error::bad("za dużo operacji naraz"));
        }
        self.write(|tx| {
            check_access(tx, device, vault)?;
            check_known(tx, vault, &request.tip)?;
            let mut log = Log::load(tx, vault)?;
            request.ops.iter().map(|op| log.push(op, device, now, content)).collect()
        })
    }

    /// Zapisuje starszą treść jako nową wersję.
    pub fn restore(
        &self,
        admin: &str,
        vault: &str,
        request: &RestoreRequest,
        now: i64,
        content: &dyn Fn(&Op) -> Result<Content>,
    ) -> Result<OpResult> {
        self.write(|tx| {
            check_admin(tx, admin)?;
            check_access(tx, admin, vault)?;
            let seq = i64::try_from(request.seq).map_err(|_| Error::not_found())?;
            let old = entry_at(tx, vault, seq)?.filter(|e| e.op.path == request.path).ok_or_else(Error::not_found)?;
            let blob = old.op.blob.ok_or_else(|| Error::bad("ta wersja to usunięcie pliku"))?;
            let op = Op {
                op_id: request.op_id.clone(),
                path: request.path.clone(),
                parent: Some(request.parent.clone()),
                blob: Some(blob),
            };
            let result = Log::load(tx, vault)?.push(&op, admin, now, content)?;
            if matches!(result, OpResult::Accepted { .. }) {
                event(tx, now, "version_restored", Some(admin), &format!("{vault} {}", request.seq))?;
            }
            Ok(result)
        })
    }

    /// Historia vaulta lub jednego pliku, od najnowszych wpisów.
    pub fn history(&self, admin: &str, vault: &str, query: &HistoryQuery) -> Result<Vec<HistoryItem>> {
        let before = query.before.map_or(i64::MAX, |b| i64::try_from(b).unwrap_or(i64::MAX));
        self.read(|tx| {
            check_admin(tx, admin)?;
            check_access(tx, admin, vault)?;
            let filter = if query.path.is_some() { "AND e.path = ?4" } else { "AND ?4 IS NULL" };
            let found = entries(
                tx,
                &format!(
                    "SELECT {ENTRY} FROM entries e
                     WHERE e.vault_id = ?1 AND e.seq < ?2 {filter} ORDER BY e.seq DESC LIMIT ?3"
                ),
                params![vault, before, PAGE as i64, query.path.as_ref().map(SyncPath::as_str)],
            )?;
            found
                .into_iter()
                .map(|entry| {
                    let device_name = tx
                        .query_row("SELECT name FROM devices WHERE id = ?1", [&entry.device_id], |r| r.get(0))
                        .optional()?;
                    Ok(HistoryItem { entry, device_name })
                })
                .collect()
        })
    }

    /// Wywołuje `f` dla każdego wpisu i sprawdza, czy historia jest ciągła,
    /// a tabela bieżących wersji zgodna z dziennikiem.
    pub fn check_log(&self, vault: &str, f: &mut dyn FnMut(&Entry)) -> Result<()> {
        self.read(|tx| {
            let broken = |what: &str| Error::Internal(format!("vault {vault}: {what}"));
            let mut last = Version::genesis(vault);
            let mut newest = std::collections::BTreeMap::new();
            loop {
                let page = entries(
                    tx,
                    &format!("SELECT {ENTRY} FROM entries e WHERE e.vault_id = ?1 AND e.seq > ?2 ORDER BY e.seq LIMIT 1000"),
                    params![vault, last.seq as i64],
                )?;
                if page.is_empty() {
                    break;
                }
                for entry in page {
                    if !entry.follows(&last) {
                        return Err(broken(&format!("wpis {} nie pasuje do historii", entry.version.seq)));
                    }
                    f(&entry);
                    newest.insert(entry.op.path.to_string(), entry.version.seq as i64);
                    last = entry.version;
                }
            }
            let mut stmt = tx.prepare("SELECT path, seq FROM current WHERE vault_id = ?1")?;
            let current = stmt
                .query_map([vault], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<std::collections::BTreeMap<String, i64>>>()?;
            if current != newest {
                return Err(broken("bieżące wersje nie zgadzają się z historią"));
            }
            Ok(())
        })
    }

    // --- Czytelna kopia ---

    /// Pliki do odświeżenia. Usunięcia są pierwsze, bo zwalniają nazwy.
    pub fn mirror_tasks(&self, vault: &str) -> Result<Vec<MirrorTask>> {
        self.read(|tx| {
            let mut stmt = tx.prepare(
                "SELECT c.path, e.hash, e.size, m.hash, m.size
                 FROM current c
                 JOIN entries e ON e.vault_id = c.vault_id AND e.seq = c.seq
                 LEFT JOIN mirror m ON m.vault_id = c.vault_id AND m.path = c.path
                 WHERE c.vault_id = ?1 AND e.hash IS NOT m.hash
                 ORDER BY e.hash IS NOT NULL, c.path",
            )?;
            let mut rows = stmt.query([vault])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                out.push(MirrorTask { path: path(r, 0)?, wanted: blob(r, 1)?, written: blob(r, 3)? });
            }
            // Plik, którego nie ma już w dzienniku (baza odtworzona ze starszej kopii).
            let mut stmt = tx.prepare(
                "SELECT m.path, m.hash, m.size FROM mirror m WHERE m.vault_id = ?1 AND NOT EXISTS
                 (SELECT 1 FROM current c WHERE c.vault_id = m.vault_id AND c.path = m.path)",
            )?;
            let mut rows = stmt.query([vault])?;
            while let Some(r) = rows.next()? {
                out.insert(0, MirrorTask { path: path(r, 0)?, wanted: None, written: blob(r, 1)? });
            }
            Ok(out)
        })
    }

    /// Po odtworzeniu bazy: zapomina stan kopii i w tej samej transakcji
    /// zapisuje, że starą trzeba odłożyć.
    pub fn forget_mirror(&self, key: &str, id: &str) -> Result<()> {
        self.write(|tx| {
            tx.execute("DELETE FROM mirror", [])?;
            set_meta(tx, key, id)
        })
    }

    /// Zapamiętuje, że te pliki w kopii są już aktualne.
    pub fn mirror_done(&self, vault: &str, tasks: &[&MirrorTask]) -> Result<()> {
        self.write(|tx| {
            for task in tasks {
                match &task.wanted {
                    Some(b) => tx.execute(
                        "INSERT INTO mirror (vault_id, path, hash, size) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT (vault_id, path) DO UPDATE SET hash = excluded.hash, size = excluded.size",
                        params![vault, task.path.as_str(), b.hash.as_str(), b.size as i64],
                    )?,
                    None => tx.execute(
                        "DELETE FROM mirror WHERE vault_id = ?1 AND path = ?2",
                        params![vault, task.path.as_str()],
                    )?,
                };
            }
            Ok(())
        })
    }
}

/// Dziennik jednego vaulta w trakcie transakcji.
struct Log<'a> {
    tx: &'a Transaction<'a>,
    vault: &'a str,
    last: Version,
    /// Nazwy istniejących plików.
    names: Names,
}

impl<'a> Log<'a> {
    fn load(tx: &'a Transaction<'a>, vault: &'a str) -> Result<Self> {
        let mut names = Names::default();
        let mut stmt = tx.prepare_cached(
            "SELECT c.path FROM current c JOIN entries e ON e.vault_id = c.vault_id AND e.seq = c.seq
             WHERE c.vault_id = ?1 AND e.hash IS NOT NULL",
        )?;
        let mut rows = stmt.query([vault])?;
        while let Some(r) = rows.next()? {
            names.insert(&path(r, 0)?);
        }
        Ok(Self { tx, vault, last: last_version(tx, vault)?, names })
    }

    fn push(
        &mut self,
        op: &Op,
        device: &str,
        now: i64,
        content: &dyn Fn(&Op) -> Result<Content>,
    ) -> Result<OpResult> {
        let rejected = |reason: &str| Ok(OpResult::Rejected { reason: reason.into() });
        if op.op_id.is_empty() || op.op_id.len() > 64 || !op.op_id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(Error::bad("niepoprawny identyfikator operacji"));
        }
        // Najpierw powtórzenia: ich `parent` jest już nieaktualny.
        let seq: Option<i64> = self
            .tx
            .prepare_cached("SELECT seq FROM entries WHERE vault_id = ?1 AND op_id = ?2")?
            .query_row(params![self.vault, op.op_id], |r| r.get(0))
            .optional()?;
        if let Some(entry) = seq.map(|s| entry_at(self.tx, self.vault, s)).transpose()?.flatten() {
            return if entry.op == *op && entry.device_id == device {
                Ok(OpResult::Accepted { entry })
            } else {
                rejected("ten identyfikator ma już inna operacja")
            };
        }
        let current: Option<i64> = self
            .tx
            .prepare_cached("SELECT seq FROM current WHERE vault_id = ?1 AND path = ?2")?
            .query_row(params![self.vault, op.path.as_str()], |r| r.get(0))
            .optional()?;
        let current = current.map(|s| entry_at(self.tx, self.vault, s)).transpose()?.flatten().map(|e| e.version);
        if current != op.parent {
            return Ok(OpResult::Stale);
        }
        match &op.blob {
            None if op.path.as_str() == VAULT_TOML => return rejected("nie można usunąć ustawień vaulta"),
            None => {}
            Some(_) => {
                if self.names.clash(&op.path).is_some() {
                    return rejected("nazwa koliduje z innym plikiem");
                }
                match content(op)? {
                    Content::Ready => {}
                    Content::Missing => return Ok(OpResult::MissingBlob),
                    Content::Rejected(reason) => return Ok(OpResult::Rejected { reason }),
                }
            }
        }
        let entry = Entry::next(&self.last, op.clone(), device, now);
        self.insert(&entry)?;
        match op.blob {
            Some(_) => self.names.insert(&op.path),
            None => self.names.remove(&op.path),
        }
        self.last = entry.version.clone();
        Ok(OpResult::Accepted { entry })
    }

    fn insert(&self, entry: &Entry) -> Result<()> {
        let (op, version) = (&entry.op, &entry.version);
        self.tx
            .prepare_cached("INSERT INTO entries VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)")?
            .execute(params![
                self.vault,
                version.seq as i64,
                version.chain.as_str(),
                op.op_id,
                op.path.as_str(),
                op.parent.as_ref().map(|p| p.seq as i64),
                op.parent.as_ref().map(|p| p.chain.as_str()),
                op.blob.as_ref().map(|b| b.hash.as_str()),
                op.blob.as_ref().map(|b| b.size as i64),
                entry.device_id,
                entry.time_ms,
            ])?;
        self.tx
            .prepare_cached(
                "INSERT INTO current (vault_id, path, seq) VALUES (?1, ?2, ?3)
                 ON CONFLICT (vault_id, path) DO UPDATE SET seq = excluded.seq",
            )?
            .execute(params![self.vault, op.path.as_str(), version.seq as i64])?;
        Ok(())
    }
}

// --- Pomocnicze ---

pub fn schema(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// Pełne sprawdzenie pliku bazy.
pub fn check_integrity(conn: &Connection) -> Result<()> {
    let result: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if result != "ok" || schema(conn)? != SCHEMA {
        return Err(Error::Internal(format!("baza jest uszkodzona albo ma inną wersję: {result}")));
    }
    Ok(())
}

fn get_meta(tx: &Transaction, key: &str) -> Result<Option<String>> {
    Ok(tx.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

fn set_meta(tx: &Transaction, key: &str, value: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO meta VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

fn event(tx: &Transaction, now: i64, kind: &str, device: Option<&str>, detail: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO events (time_ms, kind, device_id, detail) VALUES (?1, ?2, ?3, ?4)",
        params![now, kind, device, detail],
    )?;
    tx.execute("DELETE FROM events WHERE id <= ?1", [tx.last_insert_rowid() - MAX_EVENTS])?;
    Ok(())
}

fn hash(secret: &str) -> String {
    Hash::of(secret.as_bytes()).into()
}

fn unauthorized() -> Error {
    Error::api(ErrorCode::Unauthorized, "urządzenie nie jest połączone z serwerem")
}

fn forbidden() -> Error {
    Error::api(ErrorCode::Forbidden, "brak dostępu")
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Admin => "admin",
        Role::Member => "member",
    }
}

fn role(r: &Row, i: usize) -> rusqlite::Result<Role> {
    // Wszystko poza dokładnym „admin” daje mniejsze uprawnienia.
    Ok(if r.get::<_, String>(i)? == "admin" { Role::Admin } else { Role::Member })
}

fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    let ok = (1..=60).contains(&name.chars().count()) && !name.chars().any(char::is_control);
    if ok {
        Ok(name.to_string())
    } else {
        Err(Error::bad("nazwa musi mieć od 1 do 60 znaków"))
    }
}

fn active_role(tx: &Transaction, id: &str) -> Result<Role> {
    tx.query_row("SELECT role FROM devices WHERE id = ?1 AND revoked_ms IS NULL", [id], |r| role(r, 0))
        .optional()?
        .ok_or_else(unauthorized)
}

fn check_admin(tx: &Transaction, id: &str) -> Result<()> {
    match active_role(tx, id)? {
        Role::Admin => Ok(()),
        Role::Member => Err(forbidden()),
    }
}

fn check_access(tx: &Transaction, device: &str, vault: &str) -> Result<()> {
    let found = |sql: &str, values: &[&str]| -> Result<bool> {
        Ok(tx.prepare_cached(sql)?.exists(rusqlite::params_from_iter(values))?)
    };
    match active_role(tx, device)? {
        Role::Admin if found("SELECT 1 FROM vaults WHERE id = ?1", &[vault])? => Ok(()),
        Role::Admin => Err(Error::not_found()),
        Role::Member if found("SELECT 1 FROM device_vaults WHERE device_id = ?1 AND vault_id = ?2", &[device, vault])? => Ok(()),
        // Bez różnicy, czy taki vault istnieje.
        Role::Member => Err(forbidden()),
    }
}

/// Musi zostać co najmniej jeden administrator, a nieużyte kody utworzone
/// przez byłego administratora tracą ważność.
fn after_admin_lost(tx: &Transaction, id: &str) -> Result<()> {
    let left: i64 =
        tx.query_row("SELECT COUNT(*) FROM devices WHERE role = 'admin' AND revoked_ms IS NULL", [], |r| r.get(0))?;
    if left == 0 {
        return Err(Error::api(ErrorCode::LastAdmin, "to jest ostatni administrator"));
    }
    tx.execute("DELETE FROM pairings WHERE created_by = ?1", [id])?;
    Ok(())
}

/// Sprawdza listę vaultów. Administrator ma dostęp do wszystkich, więc jej nie ma.
fn check_vaults(tx: &Transaction, role: Role, vaults: &[String]) -> Result<Vec<String>> {
    if role == Role::Admin {
        return Ok(Vec::new());
    }
    let known = vault_ids(tx)?;
    if let Some(unknown) = vaults.iter().find(|v| !known.contains(v)) {
        return Err(Error::bad(format!("nie ma vaulta {unknown}")));
    }
    let mut vaults = vaults.to_vec();
    vaults.sort();
    vaults.dedup();
    Ok(vaults)
}

fn set_device_vaults(tx: &Transaction, device: &str, vaults: &[String]) -> Result<()> {
    tx.execute("DELETE FROM device_vaults WHERE device_id = ?1", [device])?;
    for vault in vaults {
        tx.execute("INSERT INTO device_vaults VALUES (?1, ?2)", [device, vault])?;
    }
    Ok(())
}

fn device(tx: &Transaction, id: &str) -> Result<DeviceInfo> {
    let mut stmt = tx.prepare_cached("SELECT vault_id FROM device_vaults WHERE device_id = ?1 ORDER BY vault_id")?;
    let vaults = stmt.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    tx.query_row(
        "SELECT name, role, created_ms, last_seen_ms, revoked_ms FROM devices WHERE id = ?1",
        [id],
        |r| {
            Ok(DeviceInfo {
                id: id.to_string(),
                name: r.get(0)?,
                role: role(r, 1)?,
                vaults,
                created_ms: r.get(2)?,
                last_seen_ms: r.get(3)?,
                revoked_ms: r.get(4)?,
            })
        },
    )
    .optional()?
    .ok_or_else(Error::not_found)
}

fn vault_ids(tx: &Transaction) -> Result<Vec<String>> {
    let mut stmt = tx.prepare_cached("SELECT id FROM vaults ORDER BY created_ms, id")?;
    let ids = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

fn vault(tx: &Transaction, id: &str) -> Result<VaultInfo> {
    let (name, created_ms) = tx
        .query_row("SELECT name, created_ms FROM vaults WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .ok_or_else(Error::not_found)?;
    let (files, bytes): (i64, i64) = tx.query_row(
        "SELECT COUNT(e.hash), COALESCE(SUM(e.size), 0) FROM current c
         JOIN entries e ON e.vault_id = c.vault_id AND e.seq = c.seq WHERE c.vault_id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let history: i64 = tx.query_row(
        "SELECT COALESCE(SUM(size), 0) FROM
         (SELECT DISTINCT hash, size FROM entries WHERE vault_id = ?1 AND hash IS NOT NULL)",
        [id],
        |r| r.get(0),
    )?;
    Ok(VaultInfo {
        id: id.to_string(),
        name,
        created_ms,
        files: files as u64,
        bytes: bytes as u64,
        history_bytes: history as u64,
        tip: last_version(tx, id)?,
    })
}

fn last_version(tx: &Transaction, vault: &str) -> Result<Version> {
    let last = tx
        .prepare_cached("SELECT seq, chain FROM entries WHERE vault_id = ?1 ORDER BY seq DESC LIMIT 1")?
        .query_row([vault], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
        .optional()?;
    match last {
        Some((seq, chain)) => Ok(Version { seq: seq as u64, chain: stored_hash(chain)? }),
        None => Ok(Version::genesis(vault)),
    }
}

fn check_known(tx: &Transaction, vault: &str, version: &Version) -> Result<()> {
    let known = *version == Version::genesis(vault)
        || i64::try_from(version.seq).is_ok_and(|seq| seq > 0)
            && tx
                .prepare_cached("SELECT 1 FROM entries WHERE vault_id = ?1 AND seq = ?2 AND chain = ?3")?
                .exists(params![vault, version.seq as i64, version.chain.as_str()])?;
    if known {
        Ok(())
    } else {
        Err(Error::api(ErrorCode::HistoryMismatch, "serwer ma inną historię niż urządzenie"))
    }
}

fn entry_at(tx: &Transaction, vault: &str, seq: i64) -> Result<Option<Entry>> {
    let sql = format!("SELECT {ENTRY} FROM entries e WHERE e.vault_id = ?1 AND e.seq = ?2");
    Ok(entries(tx, &sql, params![vault, seq])?.pop())
}

fn entries(tx: &Transaction, sql: &str, values: impl rusqlite::Params) -> Result<Vec<Entry>> {
    let mut stmt = tx.prepare_cached(sql)?;
    let mut rows = stmt.query(values)?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let parent = match (r.get::<_, Option<i64>>(4)?, r.get::<_, Option<String>>(5)?) {
            (Some(seq), Some(chain)) => Some(Version { seq: seq as u64, chain: stored_hash(chain)? }),
            _ => None,
        };
        out.push(Entry {
            version: Version { seq: r.get::<_, i64>(0)? as u64, chain: stored_hash(r.get(1)?)? },
            op: Op { op_id: r.get(2)?, path: path(r, 3)?, parent, blob: blob(r, 6)? },
            device_id: r.get(8)?,
            time_ms: r.get(9)?,
        });
    }
    Ok(out)
}

fn stored_hash(s: String) -> Result<Hash> {
    Hash::try_from(s).map_err(|e| Error::Internal(format!("baza: {e}")))
}

fn path(r: &Row, i: usize) -> Result<SyncPath> {
    SyncPath::new(&r.get::<_, String>(i)?).map_err(|e| Error::Internal(format!("baza: {e}")))
}

/// Treść z dwóch kolejnych kolumn: skrót i rozmiar.
fn blob(r: &Row, i: usize) -> Result<Option<Blob>> {
    match (r.get::<_, Option<String>>(i)?, r.get::<_, Option<i64>>(i + 1)?) {
        (Some(hash), Some(size)) => Ok(Some(Blob { hash: stored_hash(hash)?, size: size as u64 })),
        _ => Ok(None),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub struct TestDb {
        pub dir: std::path::PathBuf,
        pub db: Db,
        pub admin: String,
    }

    impl Drop for TestDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn token(name: &str) -> Hash {
        Hash::of(name.as_bytes())
    }

    fn request(p: &Pairing, name: &str) -> PairRequest {
        PairRequest {
            code_id: p.code_id.clone(),
            secret: p.secret.clone(),
            token_hash: token(name),
            device_name: name.into(),
        }
    }

    impl TestDb {
        /// Baza z administratorem „mac” i vaultami V1 i V2.
        pub fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("tw-db-{}", Ulid::new()));
            std::fs::create_dir_all(&dir).unwrap();
            let db = Db::open(&dir.join("server.db")).unwrap();
            let mut t = Self { dir, db, admin: String::new() };
            t.admin = t.add("mac", Role::Admin, &[], None);
            for id in ["V1", "V2"] {
                t.db.create_vault(&t.admin, &CreateVault { id: id.into(), name: id.into() }, 0).unwrap();
            }
            t
        }

        pub fn add(&self, name: &str, role: Role, vaults: &[&str], by: Option<&str>) -> String {
            let vaults = vaults.iter().map(|v| v.to_string()).collect();
            let code = self.db.create_pairing(by, &CreatePairing { role, vaults }, 0).unwrap();
            self.db.pair(&request(&code, name), 1).unwrap().device_id
        }

        pub fn push(&self, device: &str, vault: &str, tip: &Version, ops: Vec<Op>) -> Result<Vec<OpResult>> {
            self.db.push(device, vault, &PushRequest { tip: tip.clone(), ops }, 7, &|_| Ok(Content::Ready))
        }
    }

    pub fn op(id: &str, path: &str, parent: Option<&Version>, content: Option<&str>) -> Op {
        Op {
            op_id: id.into(),
            path: SyncPath::new(path).unwrap(),
            parent: parent.cloned(),
            blob: content.map(|c| Blob { hash: Hash::of(c.as_bytes()), size: c.len() as u64 }),
        }
    }

    fn accepted(result: &OpResult) -> Entry {
        match result {
            OpResult::Accepted { entry } => entry.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn code<T>(r: Result<T>) -> ErrorCode {
        r.err().expect("miał być błąd").code()
    }

    #[test]
    fn push_is_idempotent_and_never_overwrites() {
        let t = TestDb::new();
        let start = Version::genesis("V1");
        let first = op("1", "inbox/a.md", None, Some("a"));
        let one = accepted(&t.push(&t.admin, "V1", &start, vec![first.clone()]).unwrap()[0]);
        assert!(one.follows(&start));

        let edit = op("2", "inbox/a.md", Some(&one.version), Some("b"));
        let other = op("3", "inbox/a.md", Some(&one.version), Some("c"));
        let results = t.push(&t.admin, "V1", &start, vec![edit.clone(), other.clone(), first.clone()]).unwrap();
        let two = accepted(&results[0]);
        assert_eq!(results[1], OpResult::Stale);
        // Powtórzenie dostaje pierwotny wpis, choć wersja jest już inna.
        assert_eq!(accepted(&results[2]), one);

        // Ten sam identyfikator z inną treścią albo z innego urządzenia.
        let changed = Op { op_id: "1".into(), ..other };
        let win = t.add("win", Role::Member, &["V1"], None);
        for (device, op) in [(&t.admin, changed), (&win, first)] {
            assert!(matches!(t.push(device, "V1", &start, vec![op]).unwrap()[0], OpResult::Rejected { .. }));
        }
        // Wersja z tym samym numerem, ale z innej historii.
        let fake = Version { seq: two.version.seq, chain: Hash::of(b"x") };
        let op = op("4", "inbox/a.md", Some(&fake), None);
        assert_eq!(t.push(&t.admin, "V1", &start, vec![op.clone()]).unwrap()[0], OpResult::Stale);
        assert_eq!(code(t.push(&t.admin, "V1", &fake, vec![op])), ErrorCode::HistoryMismatch);

        let changes = t.db.changes(&win, "V1", &start, &two.version).unwrap();
        assert_eq!(changes, Changes { entries: vec![one, two], more: false });
        let mut seen = 0;
        t.db.check_log("V1", &mut |_| seen += 1).unwrap();
        assert_eq!(seen, 2);
    }

    #[test]
    fn unknown_history_is_refused() {
        let t = TestDb::new();
        let start = Version::genesis("V1");
        for (seq, chain) in [(0, b"x".as_slice()), (1, b"x"), (u64::MAX, b"x")] {
            let v = Version { seq, chain: Hash::of(chain) };
            assert_eq!(code(t.db.changes(&t.admin, "V1", &v, &start)), ErrorCode::HistoryMismatch);
            assert_eq!(code(t.db.changes(&t.admin, "V1", &start, &v)), ErrorCode::HistoryMismatch);
        }
        assert_eq!(code(t.db.changes(&t.admin, "V2", &start, &start)), ErrorCode::HistoryMismatch);
    }

    #[test]
    fn names_and_settings_are_protected() {
        let t = TestDb::new();
        let start = Version::genesis("V1");
        let ops = vec![
            op("1", VAULT_TOML, None, Some("x")),
            op("2", "inbox/Ab/x.md", None, Some("x")),
            op("3", "inbox/ab/y.md", None, Some("x")),
            op("4", "inbox/ab", None, Some("x")),
        ];
        let results = t.push(&t.admin, "V1", &start, ops).unwrap();
        let (toml, file) = (accepted(&results[0]).version, accepted(&results[1]).version);
        assert!(results[2..].iter().all(|r| matches!(r, OpResult::Rejected { .. })));
        // Usunięcie i nowa pisownia w jednej paczce.
        let ops = vec![
            op("5", VAULT_TOML, Some(&toml), None),
            op("6", "inbox/Ab/x.md", Some(&file), None),
            op("7", "inbox/ab/x.md", None, Some("x")),
        ];
        let results = t.push(&t.admin, "V1", &start, ops).unwrap();
        assert!(matches!(results[0], OpResult::Rejected { .. }));
        accepted(&results[1]);
        accepted(&results[2]);
        t.db.check_log("V1", &mut |_| {}).unwrap();
    }

    #[test]
    fn missing_content_and_errors_write_nothing() {
        let t = TestDb::new();
        let tip = Version::genesis("V1");
        let ops = vec![op("1", "inbox/a.md", None, Some("a")), op("2", "inbox/b.md", None, Some("b"))];
        let request = PushRequest { tip: tip.clone(), ops };
        let missing = t.db.push(&t.admin, "V1", &request, 0, &|_| Ok(Content::Missing)).unwrap();
        assert_eq!(missing, [OpResult::MissingBlob, OpResult::MissingBlob]);
        // Błąd w połowie paczki wycofuje całość.
        let fail = |op: &Op| if op.op_id == "2" { Err(Error::no_space()) } else { Ok(Content::Ready) };
        assert_eq!(code(t.db.push(&t.admin, "V1", &request, 0, &fail)), ErrorCode::NoSpace);
        assert_eq!(t.db.changes(&t.admin, "V1", &tip, &tip).unwrap().entries, []);
        let bad = PushRequest { tip, ops: vec![op("../x", "inbox/a.md", None, None)] };
        assert_eq!(code(t.db.push(&t.admin, "V1", &bad, 0, &fail)), ErrorCode::BadRequest);
    }

    #[test]
    fn changes_are_paged() {
        let t = TestDb::new();
        let tip = Version::genesis("V1");
        for chunk in 0..3 {
            let ops = (0..400).map(|i| op(&format!("{chunk}x{i}"), &format!("inbox/{chunk}-{i}.md"), None, Some("x")));
            t.push(&t.admin, "V1", &tip, ops.collect()).unwrap();
        }
        let mut cursor = tip.clone();
        let mut total = 0;
        loop {
            let page = t.db.changes(&t.admin, "V1", &cursor, &tip).unwrap();
            for entry in &page.entries {
                assert!(entry.follows(&cursor));
                cursor = entry.version.clone();
            }
            total += page.entries.len();
            if !page.more {
                break;
            }
        }
        assert_eq!(total, 1200);
        let info = &t.db.vaults(&t.admin).unwrap()[0];
        assert_eq!((info.files, info.bytes, info.history_bytes, &info.tip), (1200, 1200, 1, &cursor));
    }

    #[test]
    fn pairing_codes_work_once_and_expire() {
        let t = TestDb::new();
        let new = || t.db.create_pairing(Some(&t.admin), &CreatePairing { role: Role::Admin, vaults: vec![] }, 0).unwrap();
        let first = new();
        let me = t.db.pair(&request(&first, "win"), 1).unwrap();
        // Utracona odpowiedź: ten sam token dostaje to samo urządzenie.
        assert_eq!(t.db.pair(&request(&first, "win"), 2).unwrap(), me);
        assert_eq!(code(t.db.pair(&request(&first, "ktoś inny"), 2)), ErrorCode::InvalidCode);
        assert_eq!(t.db.authenticate(&token("win"), 3).unwrap(), me);
        assert_eq!(code(t.db.authenticate(&token("obcy"), 3)), ErrorCode::Unauthorized);

        let late = new();
        assert_eq!(code(t.db.pair(&request(&late, "x"), PAIRING_TTL_MS)), ErrorCode::InvalidCode);

        // Po pięciu złych próbach kod nie działa, nawet z dobrym sekretem.
        let guessed = new();
        for _ in 0..MAX_ATTEMPTS {
            let wrong = PairRequest { secret: "zly".into(), ..request(&guessed, "x") };
            assert_eq!(code(t.db.pair(&wrong, 1)), ErrorCode::InvalidCode);
        }
        assert_eq!(code(t.db.pair(&request(&guessed, "x"), 1)), ErrorCode::InvalidCode);

        // Token, kod ani sekret nie są zapisane w bazie.
        let dump = std::fs::read(t.dir.join("server.db-wal")).unwrap();
        assert!(!dump.windows(first.secret.len()).any(|w| w == first.secret.as_bytes()));
        assert!(t.db.events(&t.admin, None).unwrap().iter().all(|e| !e.detail.contains(&first.secret)));
    }

    #[test]
    fn revoked_device_loses_access_and_cannot_retry_pairing() {
        let t = TestDb::new();
        let pairing = t.db.create_pairing(None, &CreatePairing { role: Role::Admin, vaults: vec![] }, 0).unwrap();
        let win = t.db.pair(&request(&pairing, "win"), 1).unwrap().device_id;
        let unused = t.db.create_pairing(Some(&win), &CreatePairing { role: Role::Admin, vaults: vec![] }, 0).unwrap();
        t.db.revoke_device(&t.admin, &win, 5).unwrap();
        t.db.revoke_device(&t.admin, &win, 6).unwrap();

        let tip = Version::genesis("V1");
        assert_eq!(code(t.db.authenticate(&token("win"), 7)), ErrorCode::Unauthorized);
        // Także gdy żądanie przeszło logowanie tuż przed odłączeniem.
        assert_eq!(code(t.push(&win, "V1", &tip, vec![])), ErrorCode::Unauthorized);
        assert_eq!(code(t.db.devices(&win)), ErrorCode::Unauthorized);
        assert_eq!(code(t.db.pair(&request(&pairing, "win"), 8)), ErrorCode::InvalidCode);
        assert_eq!(code(t.db.pair(&request(&unused, "nowy"), 8)), ErrorCode::InvalidCode);
    }

    #[test]
    fn members_see_only_their_vaults() {
        let t = TestDb::new();
        let win = t.add("win", Role::Member, &["V1"], Some(&t.admin));
        let ids = |d: &str| t.db.vaults(d).unwrap().into_iter().map(|v| v.id).collect::<Vec<_>>();
        assert_eq!((ids(&t.admin).len(), ids(&win)), (2, vec!["V1".to_string()]));
        for vault in ["V2", "nieznany"] {
            let tip = Version::genesis(vault);
            assert_eq!(code(t.db.check_access(&win, vault)), ErrorCode::Forbidden);
            assert_eq!(code(t.db.changes(&win, vault, &tip, &tip)), ErrorCode::Forbidden);
            assert_eq!(code(t.push(&win, vault, &tip, vec![])), ErrorCode::Forbidden);
        }
        assert_eq!(code(t.db.check_access(&t.admin, "nieznany")), ErrorCode::NotFound);

        let parent = Version::genesis("V1");
        let restore = RestoreRequest { op_id: "r".into(), path: SyncPath::new("inbox/a.md").unwrap(), seq: 1, parent };
        let pairing = CreatePairing { role: Role::Admin, vaults: vec![] };
        let vault = CreateVault { id: "V3".into(), name: "x".into() };
        for result in [
            t.db.devices(&win).map(drop),
            t.db.events(&win, None).map(drop),
            t.db.create_pairing(Some(&win), &pairing, 0).map(drop),
            t.db.update_device(&win, &win, &UpdateDevice { role: Some(Role::Admin), ..Default::default() }, 0).map(drop),
            t.db.revoke_device(&win, &t.admin, 0),
            t.db.create_vault(&win, &vault, 0).map(drop),
            t.db.history(&win, "V1", &HistoryQuery::default()).map(drop),
            t.db.restore(&win, "V1", &restore, 0, &|_| Ok(Content::Ready)).map(drop),
        ] {
            assert_eq!(code(result), ErrorCode::Forbidden);
        }
        // Zmiana dostępu działa od razu.
        let change = UpdateDevice { vaults: Some(vec!["V2".into()]), ..Default::default() };
        assert_eq!(t.db.update_device(&t.admin, &win, &change, 0).unwrap().vaults, ["V2"]);
        assert_eq!(ids(&win), ["V2"]);
        let change = UpdateDevice { vaults: Some(vec!["brak".into()]), ..Default::default() };
        assert_eq!(code(t.db.update_device(&t.admin, &win, &change, 0)), ErrorCode::BadRequest);
    }

    #[test]
    fn last_admin_stays() {
        let t = TestDb::new();
        let demote = UpdateDevice { role: Some(Role::Member), ..Default::default() };
        assert_eq!(code(t.db.revoke_device(&t.admin, &t.admin, 0)), ErrorCode::LastAdmin);
        assert_eq!(code(t.db.update_device(&t.admin, &t.admin, &demote, 0)), ErrorCode::LastAdmin);
        t.db.check_access(&t.admin, "V1").unwrap();
        let win = t.add("win", Role::Admin, &[], None);
        t.db.update_device(&win, &t.admin, &demote, 0).unwrap();
        assert_eq!(code(t.db.check_access(&t.admin, "V1")), ErrorCode::Forbidden);
        assert_eq!(code(t.db.revoke_device(&win, &win, 0)), ErrorCode::LastAdmin);
    }

    #[test]
    fn restore_creates_a_new_version() {
        let t = TestDb::new();
        let start = Version::genesis("V1");
        let one = accepted(&t.push(&t.admin, "V1", &start, vec![op("1", "inbox/a.md", None, Some("a"))]).unwrap()[0]);
        let ops = vec![op("2", "inbox/a.md", Some(&one.version), None)];
        let two = accepted(&t.push(&t.admin, "V1", &start, ops).unwrap()[0]);

        let request = |seq, parent: &Version| RestoreRequest {
            op_id: "r1".into(),
            path: SyncPath::new("inbox/a.md").unwrap(),
            seq,
            parent: parent.clone(),
        };
        let restore = |r: &RestoreRequest| t.db.restore(&t.admin, "V1", r, 0, &|_| Ok(Content::Ready));
        assert_eq!(restore(&request(1, &one.version)).unwrap(), OpResult::Stale);
        assert_eq!(code(restore(&request(2, &two.version))), ErrorCode::BadRequest);
        assert_eq!(code(restore(&request(9, &two.version))), ErrorCode::NotFound);
        let wrong = RestoreRequest { path: SyncPath::new("inbox/b.md").unwrap(), ..request(1, &two.version) };
        assert_eq!(code(restore(&wrong)), ErrorCode::NotFound);
        let three = accepted(&restore(&request(1, &two.version)).unwrap());
        assert_eq!((three.version.seq, &three.op.blob), (3, &one.op.blob));
        assert_eq!(accepted(&restore(&request(1, &two.version)).unwrap()), three);

        let path = SyncPath::new("inbox/a.md").ok();
        let history = t.db.history(&t.admin, "V1", &HistoryQuery { path, before: Some(3) }).unwrap();
        assert_eq!(history.iter().map(|h| h.entry.version.seq).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(history[0].device_name.as_deref(), Some("mac"));
        assert_eq!(t.db.history(&t.admin, "V1", &HistoryQuery::default()).unwrap().len(), 3);
    }

    #[test]
    fn damaged_log_is_detected() {
        let t = TestDb::new();
        let ops = vec![op("1", "inbox/a.md", None, Some("a")), op("2", "inbox/b.md", None, Some("b"))];
        t.push(&t.admin, "V1", &Version::genesis("V1"), ops).unwrap();
        t.db.conn().execute("UPDATE entries SET time_ms = 1 WHERE seq = 1", []).unwrap();
        assert!(t.db.check_log("V1", &mut |_| {}).is_err());
        t.db.conn().execute("UPDATE entries SET time_ms = 7 WHERE seq = 1", []).unwrap();
        t.db.check_log("V1", &mut |_| {}).unwrap();
        t.db.conn().execute("DELETE FROM current WHERE path = 'inbox/b.md'", []).unwrap();
        assert!(t.db.check_log("V1", &mut |_| {}).is_err());
    }

    #[test]
    fn newer_database_is_refused() {
        let t = TestDb::new();
        t.db.conn().pragma_update(None, "user_version", SCHEMA + 1).unwrap();
        assert!(Db::open(&t.dir.join("server.db")).is_err());
    }
}
