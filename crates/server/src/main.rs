//! `titanium-server`: serwer i polecenia do jego obsługi.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use titanium_server::backup::{self, db_path};
use titanium_server::db::{now_ms, Db};
use titanium_server::http::{self, App};
use titanium_server::storage::Storage;
use titanium_server::{mirror, tls, Error, Result};
use titanium_sync::api::{valid_address, CreatePairing, PairingCode, Role};
use tokio::signal::unix::{signal, SignalKind};

const HELP: &str = "\
titanium-server <polecenie> [opcje]

Foldery (opcje albo zmienne TITANIUM_STATE i TITANIUM_DATA):
  --state <folder>   baza i klucz serwera (SSD)
  --data <folder>    pliki vaultów; folder musi już istnieć

Polecenia:
  serve              uruchamia serwer
      --listen <adres:port>    domyślnie 0.0.0.0:8443
      --host-status <plik>     stan komputera w JSON, tylko do odczytu
      --max-file-mb <liczba>   największy plik, domyślnie 200
      --reserve-gb <liczba>    wolne miejsce do zachowania, domyślnie 5
  pair-admin         wypisuje jednorazowy kod dla nowego administratora
      --address <host:port>    adres, pod którym urządzenie widzi serwer
  export-db          zapisuje kopię bazy na dysku z danymi
  restore            odtwarza bazę z kopii (serwer musi być zatrzymany)
      --from <plik>            kopia bazy
      --replace                zastępuje obecną bazę (stara zostaje odłożona)
      --allow-missing          odtwarza mimo brakujących treści plików
  verify             sprawdza bazę, historię i wszystkie pliki
  health             sprawdza, czy serwer działa (dla Dockera)
      --address <ip:port>      domyślnie 127.0.0.1:8443
";

/// Mniej niż limit procesów kontenera w `deploy/compose.yml`. Operacje na
/// bazie i tak czekają na siebie.
const BLOCKING_THREADS: usize = 64;

const FLAGS: &[&str] = &["replace", "allow-missing"];

struct Args(HashMap<String, String>);

impl Args {
    fn parse(args: &[String], allowed: &[&str]) -> Result<Self> {
        let mut out = HashMap::new();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let name = arg.strip_prefix("--").filter(|n| ["state", "data"].contains(n) || allowed.contains(n));
            let name = name.ok_or_else(|| Error::bad(format!("nieznana opcja: {arg}")))?;
            let value = match FLAGS.contains(&name) {
                true => String::new(),
                false => args.next().cloned().ok_or_else(|| Error::bad(format!("brak wartości: {arg}")))?,
            };
            if out.insert(name.to_string(), value).is_some() {
                return Err(Error::bad(format!("powtórzona opcja: {arg}")));
            }
        }
        Ok(Self(out))
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    fn need(&self, name: &str) -> Result<&str> {
        self.get(name).ok_or_else(|| Error::bad(format!("podaj --{name}")))
    }

    fn folder(&self, name: &str, variable: &str) -> Result<PathBuf> {
        match self.get(name) {
            Some(path) => Ok(path.into()),
            None => std::env::var_os(variable)
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| Error::bad(format!("podaj --{name} albo ustaw {variable}"))),
        }
    }

    /// Liczba pomnożona przez `unit` (np. MB na bajty).
    fn size(&self, name: &str, default: u64, unit: u64) -> Result<u64> {
        let value = self.get(name).map_or(Ok(default), str::parse).ok();
        value.and_then(|v| v.checked_mul(unit)).ok_or_else(|| Error::bad(format!("niepoprawna liczba: --{name}")))
    }
}

fn main() -> ExitCode {
    // Baza, klucz i pliki tylko dla użytkownika serwera.
    rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o077));
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("błąd: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<bool> {
    let Some((command, rest)) = args.split_first().filter(|(c, _)| !["help", "--help", "-h"].contains(&c.as_str()))
    else {
        print!("{HELP}");
        return Ok(true);
    };
    let allowed: &[&str] = match command.as_str() {
        "serve" => &["listen", "host-status", "max-file-mb", "reserve-gb"],
        "pair-admin" | "health" => &["address"],
        "restore" => &["from", "replace", "allow-missing"],
        "export-db" | "verify" => &[],
        _ => return Err(Error::bad(format!("nieznane polecenie: {command} (lista: titanium-server help)"))),
    };
    let args = Args::parse(rest, allowed)?;
    let state = args.folder("state", "TITANIUM_STATE")?;
    let storage = Storage {
        data: args.folder("data", "TITANIUM_DATA")?,
        max_blob: args.size("max-file-mb", 200, 1024 * 1024)?,
        reserve: args.size("reserve-gb", 5, 1024 * 1024 * 1024)?,
    };
    match command.as_str() {
        "serve" => serve(&args, state, storage)?,
        "pair-admin" => pair_admin(&args, &state, &storage)?,
        "health" => {
            let address = args.get("address").unwrap_or("127.0.0.1:8443");
            let address = address.parse().map_err(|_| Error::bad("adres musi mieć postać ip:port"))?;
            tls::check_health(&state, address)?;
        }
        "export-db" => {
            open_existing(&state, &storage)?;
            backup::export(&state, &storage)?;
            println!("Zapisano {}", storage.export_dir().join("server.db").display());
        }
        "restore" => {
            if db_path(&state).try_exists()? && args.get("replace").is_none() {
                return Err(Error::bad("baza już istnieje; aby ją zastąpić, dodaj --replace"));
            }
            std::fs::create_dir_all(&state)?;
            let from = Path::new(args.need("from")?);
            let summary = backup::restore(from, &state, &storage, args.get("allow-missing").is_some())?;
            tls::ensure_key(&state)?;
            println!("Odtworzono bazę. Wszystkie urządzenia trzeba sparować od nowa.\n{summary}");
        }
        _ => {
            let problems = backup::verify(&state, &storage)?;
            for problem in &problems {
                println!("{problem}");
            }
            println!("Problemy: {}", problems.len());
            return Ok(problems.is_empty());
        }
    }
    Ok(true)
}

/// Otwiera bazę, której serwer już używał. Nigdy nie tworzy nowej.
fn open_existing(state: &Path, storage: &Storage) -> Result<Db> {
    if !db_path(state).is_file() {
        return Err(Error::Internal("brakuje pliku server.db".into()));
    }
    let db = Db::open(&db_path(state))?;
    storage.check_instance(&db)?;
    Ok(db)
}

fn serve(args: &Args, state: PathBuf, storage: Storage) -> Result<()> {
    std::fs::create_dir_all(&state)?;
    let _lock = backup::lock(&state)?;
    // Najpierw to, bo otwarcie bazy utworzyłoby nową, pustą.
    if !db_path(&state).try_exists()? && storage.instance_marker().try_exists()? {
        return Err(Error::Internal(
            "na dysku są dane serwera, ale brakuje bazy. Odtwórz ją: titanium-server restore".into(),
        ));
    }
    let db = Db::open(&db_path(&state))?;
    if db.meta("initialized")?.is_none() {
        tls::ensure_key(&state)?;
    }
    storage.check_instance(&db)?;
    mirror::set_aside(&db, &storage)?;
    let (tls, fingerprint) = tls::load(&state)?;
    for vault in db.vault_ids()? {
        storage.clean_uploads(&vault)?;
    }

    let listen = args.get("listen").unwrap_or("0.0.0.0:8443");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .max_blocking_threads(BLOCKING_THREADS)
        .enable_all()
        .build()?;
    let app = runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind(listen).await?;
        let (mut term, mut int) = (signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?);
        let address = listener.local_addr()?;
        let app = App::start(db, storage, state, args.get("host-status").map(PathBuf::from));
        println!("titanium-server {} działa: {address}", env!("CARGO_PKG_VERSION"));
        println!("Odcisk klucza: {fingerprint}");
        http::serve(listener, tls, app.clone(), async move {
            tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} }
        })
        .await;
        Ok::<_, Error>(app)
    })?;
    runtime.shutdown_timeout(Duration::from_secs(10));
    app.db.checkpoint()?;
    println!("Zatrzymano.");
    Ok(())
}

fn pair_admin(args: &Args, state: &Path, storage: &Storage) -> Result<()> {
    let address = args.need("address")?;
    if !valid_address(address) {
        return Err(Error::bad("adres musi mieć postać host:port"));
    }
    let db = open_existing(state, storage)?;
    let (_, fingerprint) = tls::load(state)?;
    let pairing = db.create_pairing(None, &CreatePairing { role: Role::Admin, vaults: Vec::new() }, now_ms())?;
    let code = PairingCode {
        address: address.into(),
        fingerprint,
        code_id: pairing.code_id,
        secret: pairing.secret,
    };
    println!("{code}");
    eprintln!("Kod działa 10 minut i tylko raz. Nikomu go nie wysyłaj.");
    Ok(())
}
