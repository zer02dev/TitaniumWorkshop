//! Synchronizacja w tle (`titanium_client::agent`), tak jak w aplikacji.

use super::*;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use titanium_client::agent::{Agent, Host, Phase, Question, Status};
use titanium_sync::conflicts::Choice;

/// Magazyn haseł w pamięci i usługa, która synchronizuje podany folder.
#[derive(Clone, Default)]
struct FakeHost {
    tokens: Arc<Mutex<HashMap<String, String>>>,
    cloud: Arc<Mutex<Option<PathBuf>>>,
    locked: Arc<AtomicBool>,
}

impl Host for FakeHost {
    fn save_token(&self, key: &str, token: &str) -> Result<(), String> {
        if self.locked.load(Ordering::SeqCst) {
            return Err("magazyn haseł jest niedostępny".into());
        }
        self.tokens.lock().unwrap().insert(key.into(), token.into());
        Ok(())
    }

    fn load_token(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.tokens.lock().unwrap().get(key).cloned())
    }

    fn delete_token(&self, key: &str) -> Result<(), String> {
        self.tokens.lock().unwrap().remove(key);
        Ok(())
    }

    fn synced_by(&self, root: &Path) -> Option<String> {
        let cloud = self.cloud.lock().unwrap();
        cloud.as_ref().filter(|c| root.starts_with(c)).map(|_| "Chmura".into())
    }

    fn changed(&self) {}
}

struct App {
    agent: Agent,
    host: FakeHost,
    dir: PathBuf,
    root: PathBuf,
}

impl App {
    fn new(server: &Server, name: &str) -> Self {
        let dir = server.base.join(name);
        let host = FakeHost::default();
        let agent = Agent::new(dir.join("sync"), Box::new(host.clone()), Arc::default()).unwrap();
        Self { agent, host, root: dir.join("vault"), dir }
    }

    fn paired(server: &Server, name: &str) -> Self {
        let app = Self::new(server, name);
        app.agent.pair(&server.admin_code().to_string(), name).unwrap();
        app
    }

    /// Jak watcher aplikacji.
    fn write(&self, rel: &str, content: &str) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
        self.agent.files_changed();
    }

    fn read(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.root.join(rel)).ok()
    }

    fn init(&self) {
        self.write(".titanium/vault.toml", &format!("id = \"{VAULT}\"\nname = \"Testowy\"\n"));
        self.agent.open(Some(&self.root));
    }

    fn status(&self) -> Status {
        self.agent.overview().status.unwrap()
    }

    fn wait_for(&self, phase: Phase) -> Status {
        wait_until(&format!("{phase:?}"), || self.status().phase == phase);
        self.status()
    }

    fn question(&self) -> (u64, Question) {
        let status = self.wait_for(Phase::Waiting);
        (status.question_id, status.question.unwrap())
    }

    fn accept(&self) -> Question {
        let (id, question) = self.question();
        self.agent.answer(&self.root, id, true).unwrap();
        question
    }

    /// Łączy nowy vault z pustym serwerem.
    fn link(&self) {
        self.init();
        self.agent.link(&self.root).unwrap();
        assert!(matches!(self.accept(), Question::Join { join: titanium_sync::state::JoinKind::Upload, .. }));
        self.wait_for(Phase::Synced);
    }

    fn download(&self) {
        self.agent.download(VAULT, &self.root).unwrap();
        self.agent.open(Some(&self.root));
        self.wait_for(Phase::Synced);
    }
}

#[test]
fn background_sync_connects_devices_and_resolves_conflicts() {
    let server = Server::start(&[]);
    let a = App::paired(&server, "a");
    a.init();
    a.write("inbox/a.txt", "początek\n");
    a.agent.link(&a.root).unwrap();
    let (id, question) = a.question();
    assert!(matches!(question, Question::Join { upload: 2, download: 0, .. }));
    // Przed zgodą nic nie trafia na serwer, a stare pytanie nie działa.
    assert!(!server.files().contains_key("inbox/a.txt"));
    assert!(a.agent.answer(&a.root, id + 1, true).is_err());
    assert!(a.agent.answer(&a.dir, id, true).is_err());
    a.agent.answer(&a.root, id, true).unwrap();
    a.wait_for(Phase::Synced);

    // Zwykłe urządzenie z kodem z aplikacji.
    let b = App::new(&server, "b");
    let (code, _) = a.agent.create_code(Role::Member, vec![VAULT.into()]).unwrap();
    b.agent.pair(&code, "b").unwrap();
    assert!(b.agent.pair(&code, "drugi raz").is_err());
    assert!(b.agent.create_code(Role::Admin, Vec::new()).is_err());
    b.download();
    assert_eq!(b.read("inbox/a.txt").as_deref(), Some("początek\n"));

    // Zmiany przechodzą w obie strony bez żadnego kliknięcia.
    a.write("inbox/z-a.txt", "A");
    wait_until("zmiana z A", || b.read("inbox/z-a.txt").is_some());
    b.write("inbox/z-b.txt", "B");
    wait_until("zmiana z B", || a.read("inbox/z-b.txt").is_some());

    // Konflikt: obie wersje zostają, a decyzja dociera na drugie urządzenie.
    b.agent.open(None);
    a.write("inbox/a.txt", "wersja A\n");
    wait_until("wersja A na serwerze", || server.files().get("inbox/a.txt").is_some_and(|t| t == "wersja A\n"));
    b.write("inbox/a.txt", "wersja B\n");
    b.agent.open(Some(&b.root));
    wait_until("konflikt na B", || !b.agent.conflicts(&b.root).unwrap().is_empty());
    wait_until("konflikt na A", || {
        let found = a.agent.conflicts(&a.root).unwrap();
        found.first().is_some_and(|c| a.agent.conflict(&a.root, &c.id).is_ok_and(|d| d.others.len() == 1))
    });
    let id = a.agent.conflicts(&a.root).unwrap()[0].id.clone();
    let details = a.agent.conflict(&a.root, &id).unwrap();
    assert_eq!(details.current.unwrap().text.as_deref(), Some("wersja A\n"));
    assert_eq!(details.others[0].text.as_deref(), Some("wersja B\n"));
    let choice = Choice::Text { text: "wersja A i B\n".into() };
    a.agent.resolve(&a.root, &id, &details.seen, choice).unwrap();
    wait_until("rozwiązanie na B", || {
        b.read("inbox/a.txt").as_deref() == Some("wersja A i B\n") && b.agent.conflicts(&b.root).unwrap().is_empty()
    });

    // Token jest tylko w magazynie haseł.
    for app in [&a, &b] {
        let tokens: Vec<String> = app.host.tokens.lock().unwrap().values().cloned().collect();
        assert_eq!(tokens.len(), 1);
        for (name, content) in read_tree(&app.dir) {
            assert!(!content.contains(&tokens[0]), "token w pliku {name}");
        }
        assert!(!format!("{:?}", app.agent.overview()).contains(&tokens[0]));
        app.agent.shutdown();
    }
}

#[test]
fn mass_deletion_waits_and_refusal_brings_files_back() {
    let server = Server::start(&[]);
    let a = App::paired(&server, "a");
    for i in 0..30 {
        a.write(&format!("inbox/{i}.txt"), &format!("plik {i}"));
    }
    a.link();
    // Vault jest zamknięty, więc żaden przebieg nie zacznie się w trakcie usuwania.
    a.agent.open(None);
    for i in 0..30 {
        fs::remove_file(a.root.join(format!("inbox/{i}.txt"))).unwrap();
    }
    a.agent.open(Some(&a.root));
    let (id, question) = a.question();
    assert!(matches!(question, Question::DeleteThere { paths } if paths.len() == 30));
    wait_until("czytelna kopia", || server.files().len() == 31);

    // Odmowa: nowy podgląd, a po zgodzie wszystkie pliki wracają.
    a.agent.answer(&a.root, id, false).unwrap();
    assert!(matches!(a.accept(), Question::Join { download: 30, upload: 0, different: 0, .. }));
    a.wait_for(Phase::Synced);
    assert_eq!(a.read("inbox/7.txt").as_deref(), Some("plik 7"));
    assert_eq!(server.files().len(), 31);
    a.agent.shutdown();
}

#[test]
fn slow_mass_deletion_is_stopped_while_syncing() {
    let server = Server::start(&[]);
    let a = App::paired(&server, "a");
    for i in 0..40 {
        a.write(&format!("inbox/{i}.txt"), &format!("plik {i}"));
    }
    a.link();
    wait_until("wszystkie pliki na serwerze", || server.files().len() == 41);
    for i in 0..40 {
        fs::remove_file(a.root.join(format!("inbox/{i}.txt"))).unwrap();
        a.agent.sync_now();
        std::thread::sleep(Duration::from_millis(100));
    }
    wait_until("pytanie o resztę plików", || {
        a.agent.sync_now();
        matches!(a.status().question, Some(Question::DeleteThere { paths }) if paths.len() >= 20)
    });
    // Bez zgody przeszło najwyżej 20 usunięć.
    std::thread::sleep(Duration::from_secs(3));
    assert!(server.files().len() >= 21, "{}", server.files().len());
    a.agent.shutdown();
}

#[test]
fn background_sync_survives_server_restarts_and_app_restarts() {
    let server = Server::start(&[]);
    let a = App::paired(&server, "a");
    a.link();
    server.stop();
    a.write("inbox/offline.txt", "bez sieci");
    a.agent.sync_now();
    a.wait_for(Phase::Offline);
    server.run();
    // Bez żadnego kliknięcia.
    wait_until("powrót połączenia", || server.files().contains_key("inbox/offline.txt"));

    // Druga kopia aplikacji nie może używać tych samych ustawień.
    let again = || Agent::new(a.dir.join("sync"), Box::new(a.host.clone()), Arc::default());
    assert!(again().is_err());
    let App { agent, host, dir, root } = a;
    agent.shutdown();
    drop(agent);

    fs::write(root.join("inbox/zamknieta.txt"), "zmiana przy zamkniętej aplikacji").unwrap();
    let agent = Agent::new(dir.join("sync"), Box::new(host.clone()), Arc::default()).unwrap();
    let a = App { agent, host, dir, root };
    a.agent.open(Some(&a.root));
    wait_until("zmiana po uruchomieniu", || server.files().contains_key("inbox/zamknieta.txt"));

    // Po zamknięciu vaulta jego zmiany już nie są wysyłane.
    a.agent.open(None);
    assert!(a.agent.overview().status.is_none());
    a.write("inbox/po.txt", "x");
    std::thread::sleep(Duration::from_secs(4));
    assert!(!server.files().contains_key("inbox/po.txt"));

    // Odłączone urządzenie dostaje błąd, a nie ciche „zsynchronizowano”.
    let (admin, _) = server.pair_admin();
    let id = a.agent.overview().server.unwrap().me.device_id;
    a.agent.open(Some(&a.root));
    a.wait_for(Phase::Synced);
    admin.revoke_device(&id).unwrap();
    a.agent.sync_now();
    assert!(a.wait_for(Phase::Error).message.is_some());
    // Po ponownym sparowaniu wspólna historia zostaje, więc nie ma pytań.
    a.agent.pair(&server.admin_code().to_string(), "a").unwrap();
    a.write("inbox/nowa.txt", "nowa");
    wait_until("zmiana po ponownym sparowaniu", || server.files().contains_key("inbox/nowa.txt"));
    assert_eq!(a.status().question_id, 0);
    assert_eq!(a.host.tokens.lock().unwrap().len(), 1);
    a.agent.shutdown();
}

#[test]
fn doubtful_folders_are_never_synced() {
    let server = Server::start(&[]);
    let a = App::paired(&server, "a");

    // Folder innej usługi: nie da się połączyć ani do niego pobrać.
    *a.host.cloud.lock().unwrap() = Some(a.dir.clone());
    a.init();
    assert!(a.agent.link(&a.root).unwrap_err().contains("Chmura"));
    assert!(a.agent.download(VAULT, &a.dir.join("nowy")).is_err());
    *a.host.cloud.lock().unwrap() = None;
    a.write("inbox/a.txt", "nowa wersja");
    a.link();

    // Pobieranie tylko do pustego folderu.
    assert!(a.agent.download(VAULT, &a.root).is_err());
    let full = a.dir.join("zajety");
    fs::create_dir_all(&full).unwrap();
    fs::write(full.join("plik"), "ważny").unwrap();
    assert!(a.agent.download(VAULT, &full).is_err());
    assert!(a.agent.download("NIEMA", &a.dir.join("inny")).is_err());
    assert!(!a.dir.join("inny").exists());

    // Usługa pojawiła się po połączeniu: zmiany czekają.
    *a.host.cloud.lock().unwrap() = Some(a.dir.clone());
    a.write("inbox/b.txt", "x");
    assert!(a.wait_for(Phase::Error).message.unwrap().contains("Chmura"));
    assert!(!server.files().contains_key("inbox/b.txt"));
    *a.host.cloud.lock().unwrap() = None;
    a.agent.sync_now();
    a.wait_for(Phase::Synced);

    // Starsza kopia w tym samym miejscu nie cofa plików na serwerze.
    a.agent.open(None);
    fs::rename(&a.root, a.dir.join("stary")).unwrap();
    a.write(".titanium/vault.toml", &format!("id = \"{VAULT}\"\nname = \"Testowy\"\n"));
    a.write("inbox/a.txt", "stara wersja");
    a.agent.open(Some(&a.root));
    assert!(a.wait_for(Phase::Error).must_reconnect);
    a.agent.reconnect(&a.root).unwrap();
    assert!(matches!(a.accept(), Question::Join { different: 1, .. }));
    a.wait_for(Phase::Synced);
    assert_eq!(a.read("inbox/a.txt").as_deref(), Some("nowa wersja"));
    assert_eq!(a.agent.conflicts(&a.root).unwrap().len(), 1);

    // Po odłączeniu vaulta pliki zostają.
    a.agent.unlink(&a.root).unwrap();
    assert!(!a.agent.overview().linked && a.read("inbox/a.txt").is_some());
    a.agent.shutdown();
}

#[test]
fn pairing_can_be_repeated_and_never_stores_an_open_token() {
    let server = Server::start(&[]);
    let code = server.admin_code();
    let a = App::new(&server, "a");

    a.host.locked.store(true, Ordering::SeqCst);
    assert!(a.agent.pair(&code.to_string(), "a").is_err());
    assert!(a.agent.overview().server.is_none());
    a.host.locked.store(false, Ordering::SeqCst);

    server.stop();
    assert!(a.agent.pair(&code.to_string(), "a").is_err());
    let token = a.host.tokens.lock().unwrap().values().next().unwrap().clone();
    server.run();
    // Serwer przyjął parowanie, ale odpowiedź nie dotarła do aplikacji.
    Client::pair(&code, &Token::from_saved(token.clone()), "a").unwrap();
    a.agent.pair(&code.to_string(), "a").unwrap();
    let tokens = a.host.tokens.lock().unwrap().clone();
    assert!(tokens.len() == 1 && tokens.values().next() == Some(&token));

    // Ten sam adres z innym kluczem to inny serwer.
    let wrong = PairingCode { fingerprint: Hash::of(b"inny"), ..server.admin_code() };
    assert!(a.agent.pair(&wrong.to_string(), "a").unwrap_err().contains("inny serwer"));
    assert!(a.agent.vaults().is_ok());

    a.agent.forget_server().unwrap();
    assert!(a.agent.overview().server.is_none() && a.agent.vaults().is_err());
    let left = a.host.tokens.lock().unwrap().clone();
    assert!(!left.contains_key(tokens.keys().next().unwrap()));
}

#[test]
fn panel_shows_history_restores_files_and_manages_devices() {
    let server = Server::start(&[]);
    let a = App::paired(&server, "a");
    a.init();
    a.write("inbox/a.txt", "pierwsza");
    a.write("inbox/foto.bin", "\0\0");
    a.agent.link(&a.root).unwrap();
    a.accept();
    a.wait_for(Phase::Synced);
    let path = SyncPath::new("inbox/a.txt").unwrap();
    let versions = || {
        a.agent.history(VAULT, &HistoryQuery { path: Some(path.clone()), before: None }).unwrap()
    };
    let first = versions()[0].entry.version.clone();
    a.write("inbox/a.txt", "druga");
    wait_until("druga wersja", || versions().len() == 2);
    let preview = |seq| a.agent.preview(VAULT, &path, seq);
    assert_eq!(preview(first.seq).unwrap().text.as_deref(), Some("pierwsza"));
    assert_eq!(preview(versions()[0].entry.version.seq).unwrap().text.as_deref(), Some("druga"));
    // Numer innego pliku nie pokaże jego treści.
    let photo = SyncPath::new("inbox/foto.bin").unwrap();
    let photo_seq = a.agent.history(VAULT, &HistoryQuery { path: Some(photo.clone()), before: None }).unwrap()[0]
        .entry
        .version
        .seq;
    assert!(preview(photo_seq).is_err() && preview(u64::MAX).is_err());
    assert_eq!(a.agent.preview(VAULT, &photo, photo_seq).unwrap().text, None);

    // Nieaktualny widok niczego nie nadpisze.
    assert!(a.agent.restore_version(VAULT, &path, first.seq, &first).is_err());
    assert_eq!(versions().len(), 2);
    fs::remove_file(a.root.join("inbox/a.txt")).unwrap();
    a.agent.files_changed();
    wait_until("usunięcie", || versions().len() == 3);
    let deleted = versions()[0].entry.version.clone();
    assert!(preview(deleted.seq).is_err());
    a.agent.restore_version(VAULT, &path, first.seq, &deleted).unwrap();
    wait_until("przywrócony plik", || a.read("inbox/a.txt").as_deref() == Some("pierwsza"));
    assert_eq!(versions().len(), 4);

    // Urządzenia: tego komputera nie można odłączyć ani pozbawić roli.
    let me = a.agent.overview().server.unwrap().me.device_id;
    let member = UpdateDevice { role: Some(Role::Member), ..UpdateDevice::default() };
    assert!(a.agent.revoke_device(&me).is_err() && a.agent.update_device(&me, &member).is_err());
    let b = App::new(&server, "b");
    let (code, _) = a.agent.create_code(Role::Member, vec![VAULT.into()]).unwrap();
    b.agent.pair(&code, "b").unwrap();
    assert!(b.agent.devices().is_err() && b.agent.server_overview().is_err() && b.agent.server_events(None).is_err());
    assert!(b.agent.history(VAULT, &HistoryQuery::default()).is_err());
    let id = b.agent.overview().server.unwrap().me.device_id;
    let renamed = UpdateDevice { name: Some("laptop".into()), ..UpdateDevice::default() };
    assert_eq!(a.agent.update_device(&id, &renamed).unwrap().name, "laptop");
    a.agent.revoke_device(&id).unwrap();
    assert!(b.agent.vaults().is_err());
    assert!(a.agent.devices().unwrap().iter().any(|d| d.id == id && d.revoked_ms.is_some()));
    assert!(a.agent.server_events(None).unwrap().iter().any(|e| e.kind == "version_restored"));
    assert!(a.agent.server_overview().unwrap().host.is_none());
    a.agent.shutdown();
}
