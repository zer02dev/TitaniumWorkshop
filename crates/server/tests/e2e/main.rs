//! Prawdziwy program serwera, HTTPS i silnik synchronizacji na folderach.

mod agent;

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use titanium_client::{Client, Error, HttpRemote, Token};
use titanium_sync::api::*;
use titanium_sync::disk::{DiskFs, MAX_FILE_SIZE};
use titanium_sync::protocol::{Blob, Op, OpResult, Remote, RemoteError, Version};
use titanium_sync::store::DiskStore;
use titanium_sync::{Approval, Hash, Paused, Report, SyncError, SyncPath, SyncResult};
use ulid::Ulid;

const VAULT: &str = "01TESTVAULT";

/// `TW_SERVER_BIN` pozwala sprawdzić inny plik serwera, np. z obrazu
/// Dockera uruchomiony w emulatorze procesora.
fn program() -> std::ffi::OsString {
    std::env::var_os("TW_SERVER_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_titanium-server").into())
}

struct Server {
    base: PathBuf,
    address: String,
    options: Vec<&'static str>,
    process: Mutex<Option<Child>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.kill();
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.base);
        }
    }
}

impl Server {
    fn start(options: &[&'static str]) -> Self {
        let base = std::env::temp_dir().join(format!("tw-e2e-{}", Ulid::new()));
        fs::create_dir_all(base.join("data")).unwrap();
        let options = [&["--reserve-gb", "0"], options].concat();
        let mut server = Self { base, address: "127.0.0.1:0".into(), options, process: Mutex::new(None) };
        server.run();
        let log = server.log();
        let (_, address) = log.lines().find_map(|l| l.split_once("działa: ")).unwrap();
        server.address = address.into();
        server
    }

    fn command(&self, name: &str) -> Command {
        let mut command = Command::new(program());
        command.arg(name).arg("--state").arg(self.base.join("state")).arg("--data").arg(self.base.join("data"));
        command
    }

    fn admin(&self, name: &str, args: &[&str]) -> Output {
        self.command(name).args(args).output().unwrap()
    }

    fn log(&self) -> String {
        fs::read_to_string(self.base.join("log")).unwrap_or_default()
    }

    fn run(&self) {
        let starts = || self.log().matches("Odcisk klucza").count();
        let before = starts();
        let log = OpenOptions::new().create(true).append(true).open(self.base.join("log")).unwrap();
        let mut command = self.command("serve");
        command.args(&self.options).args(["--listen", &self.address]);
        let mut child = command.stdout(log.try_clone().unwrap()).stderr(log).spawn().unwrap();
        let start = Instant::now();
        while starts() == before {
            let exited = child.try_wait().unwrap();
            assert!(exited.is_none() && start.elapsed() < Duration::from_secs(20), "{}", self.log());
            std::thread::sleep(Duration::from_millis(5));
        }
        *self.process.lock().unwrap() = Some(child);
    }

    /// Nagłe zabicie (`kill -9`).
    fn kill(&self) {
        if let Some(mut child) = self.process.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Zwykłe zatrzymanie (`SIGTERM`), jak przez Dockera.
    fn stop(&self) {
        let mut child = self.process.lock().unwrap().take().unwrap();
        let id = child.id().to_string();
        assert!(Command::new("kill").arg(id).status().unwrap().success());
        assert!(child.wait().unwrap().success(), "{}", self.log());
    }

    fn admin_code(&self) -> PairingCode {
        let out = self.admin("pair-admin", &["--address", &self.address]);
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap().parse().unwrap()
    }

    fn pair_admin(&self) -> (Client, Me) {
        let (client, me) = Client::pair(&self.admin_code(), &Token::generate().unwrap(), "mac").unwrap();
        assert_eq!(me.role, Role::Admin);
        (client, me)
    }

    /// Paruje kolejne urządzenie kodem z panelu.
    fn pair_member(&self, admin: &Client, vaults: &[&str]) -> (Client, Me) {
        let vaults = vaults.iter().map(|v| v.to_string()).collect();
        let pairing = admin.create_pairing(&CreatePairing { role: Role::Member, vaults }).unwrap();
        let code = PairingCode { code_id: pairing.code_id, secret: pairing.secret, ..self.admin_code() };
        Client::pair(&code, &Token::generate().unwrap(), "telefon").unwrap()
    }

    fn vault(&self, admin: &Client) {
        admin.create_vault(&CreateVault { id: VAULT.into(), name: "Testowy".into() }).unwrap();
    }

    fn device(&self, name: &str, client: &Client, id: &str) -> Device {
        let dir = self.base.join(name);
        fs::create_dir_all(dir.join("vault")).unwrap();
        Device { dir, client: client.clone(), id: id.into() }
    }

    fn files(&self) -> BTreeMap<String, String> {
        read_tree(&self.base.join("data").join(VAULT).join("files"))
    }
}

struct Device {
    dir: PathBuf,
    client: Client,
    id: String,
}

impl Device {
    fn path(&self, rel: &str) -> PathBuf {
        self.dir.join("vault").join(rel)
    }

    fn write(&self, rel: &str, content: &str) {
        let path = self.path(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn read(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.path(rel)).ok()
    }

    fn init(&self) {
        self.write(".titanium/vault.toml", &format!("id = \"{VAULT}\"\nname = \"Testowy\"\n"));
    }

    fn store(&self) -> DiskStore {
        DiskStore::open(self.dir.join("state")).unwrap()
    }

    /// Za każdym razem wszystko od nowa, jak po uruchomieniu aplikacji.
    fn try_sync(&self) -> Result<SyncResult, SyncError> {
        let mut disk = DiskFs::new(self.path(""), self.dir.join("recovery"), Arc::default(), MAX_FILE_SIZE).unwrap();
        let mut store = self.store();
        let mut remote = HttpRemote::new(self.client.clone(), VAULT);
        titanium_sync::connect(&mut store, VAULT, &self.id)?;
        let mut approval = Approval::default();
        loop {
            let stop = AtomicBool::new(false);
            match titanium_sync::sync(&mut disk, &mut remote, &mut store, &approval, &stop)? {
                SyncResult::Paused(Paused::Join { kind, .. }) => approval.join = Some(kind),
                result => return Ok(result),
            }
        }
    }

    fn sync(&self) -> Report {
        match self.try_sync().unwrap() {
            SyncResult::Done(report) => report,
            other => panic!("{other:?}"),
        }
    }

    fn files(&self) -> BTreeMap<String, String> {
        read_tree(&self.path(""))
    }
}

/// Pliki folderu bez kosza.
fn read_tree(root: &Path) -> BTreeMap<String, String> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(dir).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.ends_with(".titanium/trash") {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                // Serwer może właśnie podmieniać ten plik.
                if let Ok(content) = fs::read(&path) {
                    out.insert(rel, String::from_utf8_lossy(&content).into_owned());
                }
            }
        }
    }
    let mut out = BTreeMap::new();
    if root.is_dir() {
        walk(root, root, &mut out);
    }
    out
}

fn converge(devices: &[&Device]) {
    for _ in 0..20 {
        let reports: Vec<Report> = devices.iter().map(|d| d.sync()).collect();
        if reports.iter().all(|r| *r == Report::default()) {
            for d in devices {
                assert_eq!(d.files(), devices[0].files());
            }
            return;
        }
    }
    panic!("urządzenia się nie uzgodniły");
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(90), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn code<T>(result: titanium_client::Result<T>) -> ErrorCode {
    match result {
        Err(Error::Api(code, _)) => code,
        Err(e) => panic!("{e:?}"),
        Ok(_) => panic!("miał być błąd"),
    }
}

fn blob(content: &[u8]) -> Blob {
    Blob { hash: Hash::of(content), size: content.len() as u64 }
}

fn op(path: &str, parent: Option<Version>, content: Option<&str>) -> Op {
    Op {
        op_id: Ulid::new().to_string(),
        path: SyncPath::new(path).unwrap(),
        parent,
        blob: content.map(|c| blob(c.as_bytes())),
    }
}

/// Proste liczby losowe, żeby nie dodawać biblioteki.
fn random(seed: &mut u64, max: u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed % max
}

#[test]
fn devices_sync_through_a_real_server() {
    let server = Server::start(&[]);
    let (admin, me) = server.pair_admin();
    server.vault(&admin);
    let (phone, phone_me) = server.pair_member(&admin, &[VAULT]);
    let mac = server.device("mac", &admin, &me.device_id);
    let tel = server.device("tel", &phone, &phone_me.device_id);

    mac.init();
    mac.write("projects/e36/project.md", "---\nid: 01JDA00000000000000000P001\ntype: project\ntitle: E36\n---\n\nSilnik\n");
    mac.write("inbox/zażółć gęślą.md", "jaźń");
    mac.write("inbox/pusty.md", "");
    let big: Vec<u8> = (0..5_000_000u32).map(|i| (i * 31 % 251) as u8).collect();
    fs::create_dir_all(mac.path("projects/e36/files")).unwrap();
    fs::write(mac.path("projects/e36/files/foto.jpg"), &big).unwrap();
    assert_eq!(mac.sync().problems, []);
    tel.sync();
    converge(&[&mac, &tel]);
    assert_eq!(fs::read(tel.path("projects/e36/files/foto.jpg")).unwrap(), big);
    assert_eq!(tel.read("inbox/zażółć gęślą.md").unwrap(), "jaźń");

    // Edycja różnych części, konflikt i usunięcie.
    mac.write("projects/e36/project.md", "---\nid: 01JDA00000000000000000P001\ntype: project\ntitle: E36 turbo\n---\n\nSilnik\n");
    tel.write("projects/e36/project.md", "---\nid: 01JDA00000000000000000P001\ntype: project\ntitle: E36\n---\n\nSilnik\n\nDopisek\n");
    mac.write("AGENTS.md", "mac");
    tel.write("AGENTS.md", "tel");
    fs::remove_file(mac.path("inbox/pusty.md")).unwrap();
    converge(&[&mac, &tel]);
    let project = tel.read("projects/e36/project.md").unwrap();
    assert!(project.contains("E36 turbo") && project.contains("Dopisek"), "{project}");
    assert!(["mac", "tel"].iter().all(|v| mac.files().values().any(|c| c == v)));
    assert_eq!(tel.read("inbox/pusty.md"), None);

    // Wiele plików naraz, więcej niż mieści jedna paczka i strona.
    for i in 0..510 {
        mac.write(&format!("inbox/n{i}.md"), &format!("notatka {i}"));
    }
    converge(&[&mac, &tel]);
    wait_until("czytelna kopia", || server.files() == mac.files());

    // Historia i przywrócenie starszej wersji.
    let path = SyncPath::new("projects/e36/project.md").unwrap();
    let history = admin.history(VAULT, &HistoryQuery { path: Some(path.clone()), before: None }).unwrap();
    let (newest, first) = (&history[0].entry, &history.last().unwrap().entry);
    let request = RestoreRequest {
        op_id: Ulid::new().to_string(),
        path,
        seq: first.version.seq,
        parent: newest.version.clone(),
    };
    for _ in 0..2 {
        assert!(matches!(admin.restore(VAULT, &request).unwrap(), OpResult::Accepted { .. }));
    }
    converge(&[&mac, &tel]);
    assert!(tel.read("projects/e36/project.md").unwrap().ends_with("title: E36\n---\n\nSilnik\n"));
    wait_until("kopia po przywróceniu", || server.files() == mac.files());

    let info = admin.vaults().unwrap().remove(0);
    assert_eq!(info.files as usize, mac.files().len());
    wait_until("eksport bazy", || admin.overview().unwrap().export_ms.is_some());
    let overview = admin.overview().unwrap();
    assert_eq!((overview.mirror_errors, overview.export_error, overview.host), (vec![], None, None));
    let kinds: Vec<String> = admin.events(&EventsQuery::default()).unwrap().into_iter().map(|e| e.kind).collect();
    assert!(["device_paired", "vault_created", "version_restored"].iter().all(|k| kinds.iter().any(|e| e == k)));

    server.stop();
    let out = server.admin("verify", &[]);
    assert!(out.status.success(), "{out:?}");
    // Po poprawnym zatrzymaniu wszystko jest w głównym pliku bazy.
    assert!(fs::metadata(server.base.join("state/server.db-wal")).map_or(true, |m| m.len() == 0));
}

#[test]
fn killing_the_server_loses_nothing() {
    let server = Server::start(&[]);
    let (admin, me) = server.pair_admin();
    server.vault(&admin);
    let (other, other_me) = server.pair_member(&admin, &[VAULT]);
    let devices = [server.device("a", &admin, &me.device_id), server.device("b", &other, &other_me.device_id)];
    devices[0].init();
    converge(&[&devices[0], &devices[1]]);

    let rounds = std::env::var("TW_KILLS").ok().and_then(|n| n.parse().ok()).unwrap_or(25u64);
    let mut seed = 0x5eed_u64;
    let mut written = Vec::new();
    let mut interrupted = 0;
    for round in 0..rounds {
        for (d, device) in devices.iter().enumerate() {
            for n in 0..8 {
                let text = format!("wpis-{round}-{d}-{n}.");
                // Część zmian dotyczy tych samych plików na obu urządzeniach.
                let file = match n % 2 {
                    0 => format!("inbox/wspolny-{}.md", random(&mut seed, 3)),
                    _ => format!("inbox/{d}-{round}-{n}.md"),
                };
                let old = device.read(&file).unwrap_or_default();
                device.write(&file, &format!("{old}{text}\n"));
                written.push(text);
            }
        }
        let delay = Duration::from_millis(random(&mut seed, 120));
        std::thread::scope(|scope| {
            let running: Vec<_> = devices
                .iter()
                .map(|device| {
                    scope.spawn(|| loop {
                        match device.try_sync() {
                            Ok(SyncResult::Done(report)) if report.again => {}
                            Ok(SyncResult::Done(_)) => return 0,
                            Err(SyncError::Remote(RemoteError::Offline(_))) => return 1,
                            other => panic!("{other:?}"),
                        }
                    })
                })
                .collect();
            std::thread::sleep(delay);
            server.kill();
            for thread in running {
                interrupted += thread.join().unwrap();
            }
        });
        server.run();
    }
    converge(&[&devices[0], &devices[1]]);
    assert!(interrupted > 0, "żadne zabicie nie przerwało synchronizacji");

    let files = devices[0].files();
    for text in written {
        assert!(files.values().any(|content| content.contains(&text)), "zginęło: {text}");
    }
    wait_until("czytelna kopia", || server.files() == files);
    // Po zabiciu serwer nie bierze własnych plików za ręczne zmiany.
    assert!(!server.base.join("data").join(VAULT).join("changed").exists());
    server.stop();
    let out = server.admin("verify", &[]);
    assert!(out.status.success(), "{out:?}\n{}", server.log());
}

#[test]
fn confirmed_change_survives_an_immediate_kill() {
    let server = Server::start(&[]);
    let (admin, _) = server.pair_admin();
    server.vault(&admin);
    let mut remote = HttpRemote::new(admin, VAULT);
    let mut tip = Version::genesis(VAULT);
    for i in 0..10 {
        let content = format!("treść {i}");
        let change = op(&format!("inbox/{i}.md"), None, Some(&content));
        remote.put_blob(change.blob.as_ref().unwrap(), &mut content.as_bytes()).unwrap();
        let result = remote.push(&tip, std::slice::from_ref(&change)).unwrap().remove(0);
        server.kill();
        assert!(matches!(remote.changes(&tip, &tip), Err(RemoteError::Offline(_))));
        server.run();

        let OpResult::Accepted { entry } = result else { panic!("{result:?}") };
        assert_eq!(remote.changes(&tip, &tip).unwrap().entries, std::slice::from_ref(&entry));
        let mut out = Vec::new();
        remote.get_blob(&change.blob.as_ref().unwrap().hash, &mut out).unwrap();
        assert_eq!(out, content.as_bytes());
        // Ponowienie dostaje ten sam wpis, a nie nowy.
        assert_eq!(remote.push(&tip, &[change]).unwrap(), [OpResult::Accepted { entry: entry.clone() }]);
        tip = entry.version;
    }
}

#[test]
fn access_is_limited_to_paired_devices_and_their_vaults() {
    let server = Server::start(&[]);
    let code_text = server.admin_code();
    let token = Token::generate().unwrap();
    let (admin, me) = Client::pair(&code_text, &token, "mac").unwrap();
    server.vault(&admin);
    admin.create_vault(&CreateVault { id: "INNY".into(), name: "Inny".into() }).unwrap();

    // Powtórzenie po utracie odpowiedzi działa, inne urządzenie już nie.
    assert_eq!(Client::pair(&code_text, &token, "mac").unwrap().1, me);
    assert_eq!(code(Client::pair(&code_text, &Token::generate().unwrap(), "x")), ErrorCode::InvalidCode);

    // Serwer z innym kluczem nie dostaje nawet żądania.
    let wrong = Hash::of(b"inny klucz");
    let other = Client::new(&server.address, &wrong, Some(token.clone())).unwrap();
    assert!(matches!(other.info(), Err(Error::WrongServer)));
    assert!(matches!(other.me(), Err(Error::WrongServer)));
    // Bez TLS serwer też nie odpowiada.
    let mut plain = TcpStream::connect(&server.address).unwrap();
    plain.write_all(b"GET /api/v1/info HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut reply = Vec::new();
    let _ = plain.read_to_end(&mut reply);
    assert!(!reply.starts_with(b"HTTP"));

    let (member, member_me) = server.pair_member(&admin, &[VAULT]);
    assert_eq!(member.vaults().unwrap().iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), [VAULT]);
    let stranger = Client::new(&server.address, &code_text.fingerprint, Some(Token::generate().unwrap())).unwrap();
    let nobody = Client::new(&server.address, &code_text.fingerprint, None).unwrap();
    nobody.info().unwrap();

    // Panel jest tylko dla administratora.
    for (client, expected) in [
        (&member, ErrorCode::Forbidden),
        (&stranger, ErrorCode::Unauthorized),
        (&nobody, ErrorCode::Unauthorized),
    ] {
        let restore = RestoreRequest {
            op_id: "1".into(),
            path: SyncPath::new("inbox/a.md").unwrap(),
            seq: 1,
            parent: Version::genesis(VAULT),
        };
        let pairing = CreatePairing { role: Role::Admin, vaults: vec![] };
        let vault = CreateVault { id: "NOWY".into(), name: "x".into() };
        let results = [
            code(client.overview()),
            code(client.devices()),
            code(client.update_device(&member_me.device_id, &UpdateDevice { role: Some(Role::Admin), ..Default::default() })),
            code(client.revoke_device(&me.device_id)),
            code(client.create_pairing(&pairing)),
            code(client.create_vault(&vault)),
            code(client.history(VAULT, &HistoryQuery::default())),
            code(client.restore(VAULT, &restore)),
            code(client.events(&EventsQuery::default())),
        ];
        assert_eq!(results, [expected; 9]);
    }

    // Cudzy vault: żadna operacja, nawet ze znanym skrótem treści.
    let secret = blob("tajne".as_bytes());
    HttpRemote::new(admin.clone(), "INNY").put_blob(&secret, &mut "tajne".as_bytes()).unwrap();
    let refused = |client: &Client, vault: &str| {
        let mut remote = HttpRemote::new(client.clone(), vault);
        let start = Version::genesis(vault);
        let mut out = Vec::new();
        let results = [
            remote.changes(&start, &start).map(drop),
            remote.missing_blobs(std::slice::from_ref(&secret)).map(drop),
            remote.put_blob(&secret, &mut "tajne".as_bytes()),
            remote.get_blob(&secret.hash, &mut out),
            remote.push(&start, &[op("inbox/a.md", None, Some("tajne"))]).map(drop),
        ];
        assert!(client.watch(vault, &mut |_| true).is_err());
        assert!(results.iter().all(|r| matches!(r, Err(RemoteError::Refused(_)))), "{results:?}");
        assert!(out.is_empty());
    };
    refused(&member, "INNY");
    refused(&member, "..");
    refused(&stranger, VAULT);
    // Ta sama treść w dozwolonym vaulcie nie staje się przez to dostępna.
    let mut remote = HttpRemote::new(member.clone(), VAULT);
    assert_eq!(remote.missing_blobs(std::slice::from_ref(&secret)).unwrap(), std::slice::from_ref(&secret.hash));
    assert!(matches!(remote.get_blob(&secret.hash, &mut Vec::new()), Err(RemoteError::BlobNotFound(_))));

    // Odłączenie działa od razu, także dla otwartego nasłuchu.
    let (send, signals) = mpsc::channel();
    let watching = member.clone();
    let watch = std::thread::spawn(move || watching.watch(VAULT, &mut |changed| send.send(changed).is_ok()));
    assert!(signals.recv_timeout(Duration::from_secs(10)).unwrap());
    admin.revoke_device(&member_me.device_id).unwrap();
    let start = Instant::now();
    let _ = watch.join().unwrap();
    assert!(start.elapsed() < Duration::from_secs(10));
    refused(&member, VAULT);
    assert_eq!(code(member.me()), ErrorCode::Unauthorized);
    assert_eq!(code(admin.revoke_device(&me.device_id)), ErrorCode::LastAdmin);

    // Zgadywanie: najpierw blokuje się kod, potem całe parowanie.
    let good = server.admin_code();
    let guess = PairingCode { secret: "0".repeat(40), ..good.clone() };
    for _ in 0..5 {
        assert_eq!(code(Client::pair(&guess, &token, "x")), ErrorCode::InvalidCode);
    }
    assert_eq!(code(Client::pair(&good, &Token::generate().unwrap(), "x")), ErrorCode::InvalidCode);
    wait_until("limit prób", || code(Client::pair(&guess, &token, "x")) == ErrorCode::TooManyAttempts);
    // Sparowane urządzenia działają dalej.
    admin.me().unwrap();

    // Sekretów nie ma w logu ani w plikach serwera.
    server.stop();
    let log = server.log();
    let mut haystack = log.into_bytes();
    for dir in ["state", "data"] {
        for file in walk_files(&server.base.join(dir)) {
            haystack.extend(fs::read(file).unwrap());
        }
    }
    for secret in [token.secret(), &code_text.secret, &good.secret] {
        assert!(!haystack.windows(secret.len()).any(|w| w == secret.as_bytes()));
    }
    assert!(!server.log().contains("tajne"));
}

fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(walk_files(&path));
        } else {
            out.push(path);
        }
    }
    out
}

struct Broken(usize);

impl Read for Broken {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.0 == 0 {
            return Err(io::Error::other("dysk"));
        }
        let n = buf.len().min(self.0);
        self.0 -= n;
        Ok(n)
    }
}

#[test]
fn bad_uploads_are_rejected_and_leave_nothing() {
    let server = Server::start(&["--max-file-mb", "3"]);
    let (admin, me) = server.pair_admin();
    server.vault(&admin);
    let mut remote = HttpRemote::new(admin.clone(), VAULT);
    let content = vec![7u8; 2_000_000];
    let good = blob(&content);

    let too_big = Blob { size: 4_000_000, ..good.clone() };
    assert!(matches!(remote.put_blob(&too_big, &mut &content[..]), Err(RemoteError::BlobRejected(_))));
    let other = Blob { hash: Hash::of(b"x"), ..good.clone() };
    for (blob, content) in [(&other, &content[..]), (&good, &content[..1_999_999])] {
        assert_eq!(remote.put_blob(blob, &mut &content[..]), Err(RemoteError::BlobMismatch));
    }
    let longer = Blob { size: 1_999_999, ..good.clone() };
    assert_eq!(remote.put_blob(&longer, &mut &content[..]), Err(RemoteError::BlobMismatch));
    for size in [0, 1_000_000] {
        assert_eq!(remote.put_blob(&good, &mut Broken(size)), Err(RemoteError::BlobMismatch));
    }
    assert_eq!(remote.missing_blobs(std::slice::from_ref(&good)).unwrap(), std::slice::from_ref(&good.hash));
    let missing = remote.push(&Version::genesis(VAULT), &[op("inbox/a.md", None, Some("brak"))]).unwrap();
    assert_eq!(missing, [OpResult::MissingBlob]);
    remote.put_blob(&good, &mut &content[..]).unwrap();
    let data = server.base.join("data").join(VAULT);
    wait_until("porzucone wysyłki", || walk_files(&data.join("uploads")).is_empty());
    assert_eq!(walk_files(&data.join("blobs")).len(), 1);

    // Za duży plik nie blokuje pozostałych.
    let mac = server.device("mac", &admin, &me.device_id);
    mac.init();
    mac.write("inbox/a.md", "a");
    fs::write(mac.path("inbox/duzy.bin"), vec![1u8; 4_000_000]).unwrap();
    assert_eq!(mac.sync().problems.len(), 1);
    assert_eq!(admin.vaults().unwrap()[0].files, 2);

    // Ustawienia innego vaulta nie przejdą.
    let wrong = "id = \"INNY\"";
    let start = admin.vaults().unwrap()[0].tip.clone();
    let change = op("inbox/b.md", None, Some("a"));
    assert!(matches!(remote.push(&start, &[change]).unwrap()[..], [OpResult::Accepted { .. }]));
    remote.put_blob(&blob(wrong.as_bytes()), &mut wrong.as_bytes()).unwrap();
    let path = SyncPath::new(".titanium/vault.toml").unwrap();
    let parent = admin.history(VAULT, &HistoryQuery { path: Some(path), before: None }).unwrap()[0].entry.version.clone();
    let change = op(".titanium/vault.toml", Some(parent), Some(wrong));
    assert!(matches!(remote.push(&start, &[change]).unwrap()[..], [OpResult::Rejected { .. }]));
}

#[test]
fn full_disk_stops_uploads_with_a_reason() {
    // Rezerwa większa niż każdy dysk działa jak brak miejsca.
    let mut server = Server::start(&[]);
    let (admin, me) = server.pair_admin();
    server.vault(&admin);
    let mac = server.device("mac", &admin, &me.device_id);
    mac.init();
    mac.sync();
    server.stop();
    server.options = vec!["--reserve-gb", "1000000000"];
    server.run();
    mac.write("inbox/a.md", "a");
    assert!(matches!(mac.try_sync(), Err(SyncError::Remote(RemoteError::Refused(_)))));
    let content = vec![1u8; 3_000_000];
    let sent = HttpRemote::new(admin.clone(), VAULT).put_blob(&blob(&content), &mut &content[..]);
    assert!(matches!(sent, Err(RemoteError::Refused(_))), "{sent:?}");
    wait_until("błąd eksportu", || admin.overview().unwrap().export_error.is_some());
    server.stop();
    server.options = vec!["--reserve-gb", "0"];
    server.run();
    assert_eq!(mac.sync().uploaded, 1);
}

#[test]
fn changes_wake_other_devices() {
    let server = Server::start(&[]);
    let (admin, _) = server.pair_admin();
    server.vault(&admin);
    admin.create_vault(&CreateVault { id: "INNY".into(), name: "Inny".into() }).unwrap();
    let (send, signals) = mpsc::channel();
    let watching = admin.clone();
    let watch = std::thread::spawn(move || watching.watch(VAULT, &mut |changed| !changed || send.send(()).is_ok()));
    let wait = Duration::from_secs(10);
    signals.recv_timeout(wait).unwrap();

    let push = |vault: &str, parent, content: Option<&str>| {
        let mut remote = HttpRemote::new(admin.clone(), vault);
        if let Some(c) = content {
            remote.put_blob(&blob(c.as_bytes()), &mut c.as_bytes()).unwrap();
        }
        match remote.push(&Version::genesis(vault), &[op("inbox/a.md", parent, content)]).unwrap().remove(0) {
            OpResult::Accepted { entry } => entry.version,
            other => panic!("{other:?}"),
        }
    };
    push("INNY", None, Some("a"));
    assert!(signals.recv_timeout(Duration::from_millis(500)).is_err());
    let first = push(VAULT, None, Some("a"));
    signals.recv_timeout(wait).unwrap();
    let parent = push(VAULT, Some(first.clone()), None);
    signals.recv_timeout(wait).unwrap();
    let request = RestoreRequest {
        op_id: "r1".into(),
        path: SyncPath::new("inbox/a.md").unwrap(),
        seq: first.seq,
        parent,
    };
    admin.restore(VAULT, &request).unwrap();
    signals.recv_timeout(wait).unwrap();

    // Otwarty nasłuch nie wstrzymuje zamykania serwera.
    let start = Instant::now();
    server.stop();
    assert!(start.elapsed() < Duration::from_secs(5));
    let _ = watch.join().unwrap();
}

#[test]
fn database_restores_from_the_export() {
    let server = Server::start(&[]);
    let (admin, me) = server.pair_admin();
    server.vault(&admin);
    let mut mac = server.device("mac", &admin, &me.device_id);
    mac.init();
    mac.write("inbox/a.md", "a");
    mac.sync();
    wait_until("czytelna kopia", || server.files() == mac.files());
    // Chwila na zapis w bazie, że ta kopia jest aktualna: eksport ma go objąć.
    std::thread::sleep(Duration::from_millis(500));
    assert!(server.admin("export-db", &[]).status.success());
    let export = server.base.join("data/.server/db-export/server.db");
    let kept = server.base.join("export.db");
    fs::copy(&export, &kept).unwrap();
    // Zmiany po eksporcie: serwer je zapomni, ale urządzenie je ma.
    mac.write("inbox/a.md", "a2");
    mac.write("inbox/b.md", "b");
    mac.sync();
    wait_until("czytelna kopia", || server.files() == mac.files());

    let from = ["--from", kept.to_str().unwrap()];
    let refused = |args: &[&str]| assert!(!server.admin("restore", args).status.success());
    refused(&[&from[..], &["--replace"]].concat());
    server.stop();
    refused(&from);

    // Utrata dysku z bazą: serwer nie rusza po cichu z pustą.
    fs::rename(server.base.join("state"), server.base.join("lost")).unwrap();
    let out = server.admin("serve", &["--listen", "127.0.0.1:0"]);
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("restore"));
    assert!(!server.base.join("state/server.db").exists());
    assert!(!server.admin("pair-admin", &["--address", "x:1"]).status.success());
    let out = server.admin("restore", &from);
    assert!(out.status.success(), "{out:?}");
    server.run();

    // Dawny token i dawny klucz już nie działają.
    assert_eq!(mac.client.me(), Err(Error::WrongServer));
    let (admin, me) = server.pair_admin();
    (mac.client, mac.id) = (admin.clone(), me.device_id);
    assert!(matches!(mac.try_sync().unwrap(), SyncResult::Paused(Paused::HistoryMismatch)));
    titanium_sync::reset(&mut mac.store()).unwrap();
    mac.sync();
    converge(&[&mac]);
    let contents: Vec<String> = mac.files().into_values().collect();
    assert!(["a2", "b"].iter().all(|c| contents.iter().any(|f| f == c)), "{contents:?}");
    wait_until("czytelna kopia", || server.files() == mac.files());
    server.stop();
    assert!(server.admin("verify", &[]).status.success());

    // Odłączony dysk z danymi: pusty folder zamiast właściwego.
    fs::rename(server.base.join("data"), server.base.join("wd")).unwrap();
    fs::create_dir(server.base.join("data")).unwrap();
    assert!(!server.admin("serve", &["--listen", "127.0.0.1:0"]).status.success());
    assert_eq!(fs::read_dir(server.base.join("data")).unwrap().count(), 0);
}

#[test]
fn files_are_private_and_a_second_server_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let server = Server::start(&[]);
    server.pair_admin();
    wait_until("eksport", || server.base.join("data/.server/db-export/server.db").exists());
    for file in walk_files(&server.base.join("state")).into_iter().chain(walk_files(&server.base.join("data"))) {
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{}: {mode:o}", file.display());
    }
    let out = server.admin("serve", &["--listen", "127.0.0.1:0"]);
    assert!(!out.status.success());

    // Bezczynne połączenie bez TLS nie trzyma miejsca.
    let mut idle = TcpStream::connect(&server.address).unwrap();
    idle.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    assert!(matches!(idle.read(&mut [0; 16]), Ok(0)));
    for bad in [&["serve", "--nieznana"][..], &["cos"], &["serve"]] {
        let out = Command::new(program()).args(bad).stdin(Stdio::null()).output().unwrap();
        assert!(!out.status.success());
    }
}

#[test]
fn health_check_notices_a_stopped_server_a_wrong_key_and_a_missing_disk() {
    let server = Server::start(&[]);
    let healthy = |server: &Server, address: &str| server.admin("health", &["--address", address]).status.success();
    assert!(healthy(&server, &server.address));
    // Zmienne zamiast opcji, jak w kontenerze.
    let mut command = Command::new(program());
    command.args(["health", "--address", &server.address]);
    command.env("TITANIUM_STATE", server.base.join("state")).env("TITANIUM_DATA", server.base.join("data"));
    assert!(command.status().unwrap().success());

    let other = Server::start(&[]);
    assert!(!healthy(&server, &other.address));

    fs::rename(server.base.join("data"), server.base.join("wd")).unwrap();
    fs::create_dir(server.base.join("data")).unwrap();
    assert!(!healthy(&server, &server.address));
    fs::remove_dir_all(server.base.join("data")).unwrap();
    fs::rename(server.base.join("wd"), server.base.join("data")).unwrap();
    assert!(healthy(&server, &server.address));
    server.stop();
    assert!(!healthy(&server, &server.address));
}

/// Fizyczne położenie fragmentów pliku na dysku.
fn extents(path: &Path) -> Vec<String> {
    assert!(Command::new("sync").arg(path).status().unwrap().success());
    let out = Command::new("filefrag").args(["-v", "-b4096"]).arg(path).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let out = String::from_utf8(out.stdout).unwrap();
    let physical = |line: &str| {
        let mut parts = line.split(':').map(str::trim);
        parts.next()?.parse::<u32>().ok()?;
        parts.next()?;
        Some(parts.next()?.to_string())
    };
    out.lines().filter_map(physical).collect()
}

#[test]
#[ignore = "wymaga Linuksa, Btrfs w TMPDIR i programu filefrag"]
fn readable_copy_shares_space_with_stored_versions() {
    let server = Server::start(&[]);
    let (admin, me) = server.pair_admin();
    server.vault(&admin);
    let mac = server.device("mac", &admin, &me.device_id);
    mac.init();
    let mut seed = 0x5eed_u64;
    let content: Vec<u8> = (0..20_000_000).map(|_| random(&mut seed, 256) as u8).collect();
    fs::create_dir_all(mac.path("inbox")).unwrap();
    fs::write(mac.path("inbox/duzy.bin"), &content).unwrap();
    mac.sync();
    let vault = server.base.join("data").join(VAULT);
    let copy = vault.join("files/inbox/duzy.bin");
    wait_until("czytelna kopia", || copy.exists());

    let hash = Hash::of(&content);
    let stored = extents(&vault.join("blobs").join(&hash.as_str()[..2]).join(hash.as_str()));
    assert!(!stored.is_empty());
    assert_eq!(extents(&copy), stored);
    // Dla porównania: zwykły zapis tej samej treści leży gdzie indziej.
    let plain = server.base.join("zwykla");
    fs::write(&plain, &content).unwrap();
    assert_ne!(extents(&plain), stored);
}
