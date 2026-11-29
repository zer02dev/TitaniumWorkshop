//! Sprawdza prawdziwy serwer na danych testowych.
//!
//! Kod z `pair-admin` czyta ze standardowego wejścia, więc nie trzeba go
//! nigdzie wpisywać. Na Macu, po skopiowaniu kodu:
//!
//! ```sh
//! pbpaste | cargo run --release -p titanium-client --example check_server
//! ```
//!
//! Tworzy nowy vault testowy i dwa urządzenia. Odmawia pracy, jeśli na
//! serwerze są inne vaulty niż testowe. Tokenów nie zapisuje na dysku.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;
use titanium_client::{Client, HttpRemote, Token};
use titanium_sync::api::*;
use titanium_sync::disk::{DiskFs, MAX_FILE_SIZE};
use titanium_sync::store::DiskStore;
use titanium_sync::{Approval, Paused, Report, SyncResult};
use ulid::Ulid;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const NAME: &str = "Test serwera";
const SMALL_FILES: usize = 500;
const BIG_FILE: usize = 50_000_000;

struct Device {
    dir: PathBuf,
    client: Client,
    id: String,
    vault: String,
}

impl Device {
    fn new(base: &Path, name: &str, client: Client, me: Me, vault: &str) -> Result<Self> {
        let dir = base.join(name);
        fs::create_dir_all(dir.join("vault"))?;
        Ok(Self { dir, client, id: me.device_id, vault: vault.into() })
    }

    fn write(&self, rel: &str, content: &[u8]) -> Result<()> {
        let path = self.dir.join("vault").join(rel);
        fs::create_dir_all(path.parent().ok_or("zła ścieżka")?)?;
        Ok(fs::write(path, content)?)
    }

    fn sync(&self) -> Result<Report> {
        let root = self.dir.join("vault");
        let mut disk = DiskFs::new(root, self.dir.join("recovery"), Arc::default(), MAX_FILE_SIZE)?;
        let mut store = DiskStore::open(self.dir.join("state"))?;
        let mut remote = HttpRemote::new(self.client.clone(), &self.vault);
        titanium_sync::connect(&mut store, &self.vault, &self.id)?;
        let mut approval = Approval::default();
        loop {
            let stop = AtomicBool::new(false);
            match titanium_sync::sync(&mut disk, &mut remote, &mut store, &approval, &stop)? {
                SyncResult::Done(report) => return Ok(report),
                SyncResult::Paused(Paused::Join { kind, .. }) => approval.join = Some(kind),
                SyncResult::Paused(other) => return Err(format!("synchronizacja się zatrzymała: {other:?}").into()),
            }
        }
    }

    /// Pliki vaulta bez kosza i plików roboczych.
    fn files(&self) -> Result<BTreeMap<String, Vec<u8>>> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> io::Result<()> {
            for entry in fs::read_dir(dir)? {
                let path = entry?.path();
                if path.ends_with(".titanium/trash") || path.ends_with(".titanium/tmp") {
                    continue;
                }
                if path.is_dir() {
                    walk(root, &path, out)?;
                } else {
                    let rel = path.strip_prefix(root).map_err(io::Error::other)?;
                    out.insert(rel.to_string_lossy().into_owned(), fs::read(&path)?);
                }
            }
            Ok(())
        }
        let mut out = BTreeMap::new();
        let root = self.dir.join("vault");
        walk(&root, &root, &mut out)?;
        Ok(out)
    }
}

fn check(ok: bool, what: &str) -> Result<()> {
    if !ok {
        return Err(format!("nie zgadza się: {what}").into());
    }
    println!("OK     {what}");
    Ok(())
}

fn timed<T>(what: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
    let start = Instant::now();
    let out = f()?;
    println!("CZAS   {what}: {:.1} s", start.elapsed().as_secs_f64());
    Ok(out)
}

fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

fn run(base: &Path) -> Result<()> {
    let mut code = String::new();
    io::stdin().take(1000).read_to_string(&mut code)?;
    let code: PairingCode = code.parse()?;
    let (admin, me) = Client::pair(&code, &Token::generate()?, "Test: urządzenie A")?;
    println!("OK     parowanie i klucz serwera");
    if admin.vaults()?.iter().any(|v| v.name != NAME) {
        return Err("na serwerze są prawdziwe vaulty. Ten test jest tylko dla pustego serwera".into());
    }

    let vault = Ulid::new().to_string();
    admin.create_vault(&CreateVault { id: vault.clone(), name: NAME.into() })?;
    let pairing = admin.create_pairing(&CreatePairing { role: Role::Member, vaults: vec![vault.clone()] })?;
    let code = PairingCode { code_id: pairing.code_id, secret: pairing.secret, ..code };
    let (member, member_me) = Client::pair(&code, &Token::generate()?, "Test: urządzenie B")?;
    let member_id = member_me.device_id.clone();
    let a = Device::new(base, "a", admin.clone(), me, &vault)?;
    let b = Device::new(base, "b", member.clone(), member_me, &vault)?;

    a.write(".titanium/vault.toml", format!("id = \"{vault}\"\nname = \"{NAME}\"\n").as_bytes())?;
    timed("pierwsza synchronizacja, prawie pusty vault", || a.sync())?;
    for i in 0..SMALL_FILES {
        a.write(&format!("inbox/notatka-{i}.md"), format!("Notatka {i}, zażółć gęślą jaźń\n").as_bytes())?;
    }
    let report = timed(&format!("wysłanie {SMALL_FILES} małych plików"), || a.sync())?;
    check(report.problems.is_empty() && report.uploaded == SMALL_FILES, "wysłano wszystkie małe pliki")?;
    timed(&format!("pobranie {SMALL_FILES} małych plików"), || b.sync())?;

    // Treść, której dysk nie skompresuje.
    let mut seed = 0x5eed_u64;
    let big: Vec<u8> = (0..BIG_FILE)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as u8
        })
        .collect();
    a.write("inbox/duzy.bin", &big)?;
    let size = BIG_FILE / 1_000_000;
    timed(&format!("wysłanie pliku {size} MB"), || a.sync())?;
    timed(&format!("pobranie pliku {size} MB"), || b.sync())?;
    check(a.files()? == b.files()?, "te same pliki na obu urządzeniach")?;

    a.write("inbox/notatka-0.md", b"zmiana z A\n")?;
    b.write("inbox/notatka-0.md", b"zmiana z B\n")?;
    b.write("inbox/nowa.md", b"nowa\n")?;
    fs::remove_file(a.dir.join("vault/inbox/notatka-1.md"))?;
    for device in [&a, &b, &a, &b] {
        device.sync()?;
    }
    let files = a.files()?;
    check(files == b.files()?, "te same pliki po zmianach na obu urządzeniach")?;
    let has = |text: &[u8]| files.values().any(|content| content == text);
    check(has(b"zmiana z A\n") && has(b"zmiana z B\n"), "konflikt zachował obie wersje")?;
    check(
        files.contains_key("inbox/nowa.md") && !files.contains_key("inbox/notatka-1.md"),
        "nowy plik i usunięcie",
    )?;
    let quiet = timed("przebieg bez zmian", || b.sync())?;
    check(quiet == Report::default(), "nie ma nic więcej do zrobienia")?;

    check(member.overview().is_err(), "zwykłe urządzenie nie ma dostępu do panelu")?;
    admin.revoke_device(&member_id)?;
    check(member.me().is_err(), "odłączone urządzenie nie ma dostępu")?;

    let overview = admin.overview()?;
    for (name, disk) in [("dane", overview.data_disk), ("baza", overview.state_disk)] {
        if let Some(disk) = disk {
            println!("DYSK   {name}: wolne {} z {}", gb(disk.free), gb(disk.total));
        }
    }
    let host = if overview.host.is_some() { "jest" } else { "nieznany" };
    println!("STAN   komputera: {host}");
    check(overview.export_error.is_none(), "eksport bazy bez błędu")?;
    check(overview.mirror_errors.is_empty(), "czytelna kopia bez błędów")?;
    println!("\nWszystko działa. Vault testowy na serwerze: {vault}");
    Ok(())
}

fn main() -> Result<()> {
    let base = std::env::temp_dir().join(format!("titanium-check-{}", Ulid::new()));
    fs::create_dir_all(&base)?;
    println!("Pliki testu na tym komputerze: {}", base.display());
    run(&base)
}
