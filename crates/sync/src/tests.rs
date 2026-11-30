//! Testy silnika: reguły, awarie w każdym kroku i losowe symulacje.

use crate::engine::{Approval, Paused, SyncError, SyncResult};
use crate::path::VAULT_TOML;
use crate::protocol::{Blob, Entry, Op, RemoteError};
use crate::state::JoinKind;
use crate::testing::*;
use std::collections::BTreeSet;
use std::rc::Rc;

/// Liczba symulacji w długiej serii:
/// `TW_SIM_SEEDS=20000 cargo test --release -p titanium-sync`
fn long_run() -> Option<u64> {
    std::env::var("TW_SIM_SEEDS").ok()?.parse().ok()
}

const NOTE: &str = "---\nid: N1\ntype: note\ntitle: Tytuł\nstatus: nowe\n---\nA\n\nB\n\nC\n";

/// Dwa zsynchronizowane urządzenia z tymi samymi plikami.
fn pair(files: &[(&str, &str)]) -> Vec<Device> {
    let server = Shared::<Server>::default();
    let devices = vec![Device::with_files("mac", &server, files), Device::new("win", &server)];
    converge(&devices);
    devices
}

fn problems(d: &Device) -> Vec<String> {
    d.sync().unwrap().problems.into_iter().map(|p| p.reason).collect()
}

// --- Pierwsze połączenie ---

#[test]
fn join_needs_approval_of_the_same_kind() {
    let server = Shared::<Server>::default();
    let mac = Device::with_files("mac", &server, &[("inbox/a.md", "a"), ("inbox/b.md", "b")]);
    let preview = |d: &Device, a: &Approval| match d.run(a).unwrap() {
        SyncResult::Paused(Paused::Join { kind, upload, download, same, different }) => {
            (kind, upload, download, same, different)
        }
        other => panic!("{other:?}"),
    };
    let approve = |kind| Approval { join: Some(kind), ..Approval::default() };
    assert_eq!(preview(&mac, &Approval::default()), (JoinKind::Upload, 3, 0, 0, 0));
    assert_eq!(preview(&mac, &approve(JoinKind::Merge)), (JoinKind::Upload, 3, 0, 0, 0));
    assert!(server.borrow().log.is_empty());
    mac.sync().unwrap();

    let win = Device::new("win", &server);
    assert_eq!(preview(&win, &Approval::default()), (JoinKind::Download, 0, 3, 0, 0));
    assert!(win.disk.borrow().is_empty());

    let linux = Device::with_files("linux", &server, &[("inbox/a.md", "a"), ("inbox/b.md", "X"), ("inbox/c.md", "c")]);
    assert_eq!(preview(&linux, &Approval::default()), (JoinKind::Merge, 1, 1 - 1, 2, 1));
    let devices = [mac, win, linux];
    converge(&devices);
    assert_eq!(devices[1].names(), ["inbox/a.md", "inbox/b.md", "inbox/c.md"]);
    assert_eq!(devices[0].read("inbox/b.md").as_deref(), Some("b"));
    assert_eq!(devices[0].others(), ["X"]);
}

#[test]
fn join_never_resurrects_as_delete() {
    let devices = pair(&[("inbox/a.md", "a"), ("inbox/b.md", "b")]);
    devices[0].delete("inbox/a.md");
    converge(&devices);
    // Trzecie urządzenie ma jeszcze plik, który gdzie indziej usunięto.
    let third = Device::with_files("linux", &devices[0].server, &[("inbox/a.md", "a")]);
    let all = [third, Device::new("nowy", &devices[0].server)];
    converge(&all);
    assert_eq!(all[1].names(), ["inbox/a.md", "inbox/b.md"]);
}

// --- Jedna strona ---

#[test]
fn edits_deletes_and_moves_travel() {
    let d = pair(&[("inbox/a.md", "a"), ("inbox/b.md", "b"), ("inbox/c.bin", "c")]);
    d[0].write("inbox/a.md", "a2");
    d[0].delete("inbox/b.md");
    d[0].delete("inbox/c.bin");
    d[0].write("projects/x/C.bin", "c");
    d[0].write(VAULT_TOML, TOML.replace("PLN", "EUR"));
    converge(&d);
    assert_eq!(d[1].names(), ["inbox/a.md", "projects/x/C.bin"]);
    assert_eq!(d[1].read("inbox/a.md").as_deref(), Some("a2"));
    assert!(d[1].read(VAULT_TOML).unwrap().contains("EUR"));
    assert_eq!(d[0].conflict_count(), 0);
}

#[test]
fn case_only_rename_travels() {
    let d = pair(&[("inbox/a.md", "a"), ("inbox/b.md", "b")]);
    d[0].delete("inbox/a.md");
    d[0].write("inbox/A.md", "a");
    converge(&d);
    assert_eq!(d[1].names(), ["inbox/A.md", "inbox/b.md"]);
}

// --- Zmiany po obu stronach ---

#[test]
fn both_edited_merges_or_keeps_both() {
    let d = pair(&[("projects/p/n.md", NOTE), ("inbox/x.bin", "0")]);
    d[0].write("projects/p/n.md", NOTE.replace("nowe", "gotowe"));
    d[1].write("projects/p/n.md", NOTE.replace("\nC\n", "\nC2\n"));
    d[0].sync().unwrap();
    assert_eq!(d[1].sync().unwrap().merged, BTreeSet::from([p("projects/p/n.md")]));
    converge(&d);
    assert_eq!(d[0].read("projects/p/n.md").unwrap(), NOTE.replace("nowe", "gotowe").replace("\nC\n", "\nC2\n"));
    assert_eq!(d[0].conflict_count(), 0);

    d[0].write("inbox/x.bin", "mac");
    d[1].write("inbox/x.bin", "win");
    d[0].sync().unwrap();
    d[1].sync().unwrap();
    converge(&d);
    assert_eq!(d[0].read("inbox/x.bin").as_deref(), Some("mac"));
    assert_eq!((d[0].others(), d[0].conflict_count()), (vec!["win".to_string()], 1));
}

#[test]
fn missing_base_is_a_conflict() {
    let d = pair(&[("inbox/a.md", "1\n2\n3\n")]);
    d[1].saved.borrow_mut().bases.values_mut().for_each(|content| content.clear());
    d[0].write("inbox/a.md", "A\n2\n3\n");
    d[1].write("inbox/a.md", "1\n2\nB\n");
    d[0].sync().unwrap();
    d[1].sync().unwrap();
    assert_eq!(d[1].read("inbox/a.md").as_deref(), Some("A\n2\n3\n"));
    assert_eq!(d[1].others(), ["1\n2\nB\n"]);
}

#[test]
fn delete_never_beats_edit() {
    for editor in [0, 1] {
        let d = pair(&[("inbox/a.md", "a"), ("inbox/b.md", "b")]);
        d[editor].write("inbox/a.md", "zmiana");
        d[1 - editor].delete("inbox/a.md");
        d[0].sync().unwrap();
        d[1].sync().unwrap();
        converge(&d);
        assert_eq!(d[0].read("inbox/a.md").as_deref(), Some("zmiana"));
        assert_eq!(d[0].conflict_count(), 1);
    }
    let d = pair(&[("inbox/a.md", "a"), ("inbox/b.md", "b")]);
    d[0].delete("inbox/a.md");
    d[1].delete("inbox/a.md");
    converge(&d);
    assert_eq!((d[0].names(), d[0].conflict_count()), (vec!["inbox/b.md".to_string()], 0));
}

#[test]
fn rename_and_edit_keep_both() {
    let d = pair(&[("inbox/a.md", "a"), ("inbox/b.md", "b")]);
    d[0].delete("inbox/a.md");
    d[0].write("inbox/nowa.md", "a");
    d[1].write("inbox/a.md", "zmiana");
    converge(&d);
    assert_eq!(d[0].names(), ["inbox/a.md", "inbox/b.md", "inbox/nowa.md"]);
    assert_eq!((d[0].read("inbox/a.md").as_deref(), d[0].conflict_count()), (Some("zmiana"), 1));
}

#[test]
fn new_files_with_the_same_name() {
    let d = pair(&[("projects/p/regions/r/notes/plan-2.md", "zajęte")]);
    for (device, text) in d.iter().zip(["mac", "win"]) {
        device.write("projects/p/regions/r/tasks/Plan.md", text);
        device.write("projects/p/x.canvas", text);
        device.write("inbox/takie-same.md", "to samo");
        device.write("projects/p/project.md", text);
    }
    d[0].sync().unwrap();
    let report = d[1].sync().unwrap();
    assert_eq!(report.renamed.len(), 2);
    converge(&d);
    // „plan-2” jest już zajęte w innym folderze tego projektu.
    assert_eq!(d[0].read("projects/p/regions/r/tasks/Plan-3.md").as_deref(), Some("win"));
    assert_eq!(d[0].read("projects/p/regions/r/tasks/Plan.md").as_deref(), Some("mac"));
    assert_eq!(d[0].read("projects/p/x 2.canvas").as_deref(), Some("win"));
    // project.md musi mieć swoją nazwę, więc jest konfliktem.
    assert_eq!(d[0].others(), ["win"]);
}

#[test]
fn the_same_object_is_a_conflict_not_a_copy() {
    let d = pair(&[("inbox/b.md", "b")]);
    d[0].write("projects/p/n.md", NOTE);
    d[1].write("projects/p/n.md", NOTE.replace("Tytuł", "Inny"));
    converge(&d);
    assert_eq!(d[0].names(), ["inbox/b.md", "projects/p/n.md"]);
    assert_eq!(d[0].conflict_count(), 1);
}

#[test]
fn names_differing_in_case_or_kind() {
    let d = pair(&[("inbox/b.md", "b")]);
    d[0].write("inbox/Notatka.md", "mac");
    d[1].write("inbox/notatka.md", "win");
    // Plik tam, gdzie drugie urządzenie ma folder, i odwrotnie.
    d[0].write("inbox/foto", "mac");
    d[1].write("inbox/foto/x/1.jpg", "win");
    d[1].write("inbox/foto/2.jpg", "win");
    d[0].write("projects/p/dane/x.md", "mac");
    d[1].write("projects/p/dane", "win");
    converge(&d);
    assert_eq!(
        d[0].names(),
        ["inbox/Notatka.md", "inbox/b.md", "inbox/foto", "inbox/foto-2/2.jpg", "inbox/foto-2/x/1.jpg", "inbox/notatka-2.md", "projects/p/dane-2", "projects/p/dane/x.md"]
    );
}

#[test]
fn folders_have_one_spelling() {
    let d = pair(&[("inbox/b.md", "b")]);
    d[0].write("projects/Auto/a.md", "mac");
    d[1].write("projects/auto/b.md", "win");
    d[0].sync().unwrap();
    d[1].sync().unwrap();
    assert_eq!(problems(&d[0]), [""; 0]);
    assert_eq!(problems(&d[1]), [""; 0]);
    let server: Vec<String> = d[0].server.borrow().files().into_keys().collect();
    assert_eq!(server[2..], ["projects/Auto/a.md", "projects/Auto/b.md"]);
    // Na drugim dysku folder zachował swoją pisownię, a edycja i usunięcie działają.
    d[1].write("projects/auto/a.md", "zmiana");
    d[1].delete("projects/auto/b.md");
    d[1].sync().unwrap();
    d[0].sync().unwrap();
    assert_eq!(d[0].read("projects/Auto/a.md").as_deref(), Some("zmiana"));
    assert_eq!(d[0].names().len(), 2);

    // Usunięty folder nie wraca, gdy ktoś utworzył go z inną pisownią.
    let d = pair(&[("projects/auto/a.md", "a"), ("inbox/b.md", "b")]);
    d[0].delete("projects/auto/a.md");
    d[0].sync().unwrap();
    d[0].write("projects/Auto/nowy.md", "n");
    d[0].sync().unwrap();
    converge(&d);
    assert_eq!(d[1].names(), ["inbox/b.md", "projects/Auto/nowy.md"]);
}

#[test]
fn clashing_and_unreadable_local_files_are_not_deleted() {
    let d = pair(&[("inbox/a.md", "a"), ("inbox/b.md", "b"), ("projects/p/c.md", "c")]);
    d[0].write("inbox/A.md", "inny");
    d[0].delete("projects/p/c.md");
    d[0].held.borrow_mut().insert("projects/p".into());
    assert_eq!(problems(&d[0]).len(), 3);
    d[1].sync().unwrap();
    assert_eq!(d[1].names(), ["inbox/a.md", "inbox/b.md", "projects/p/c.md"]);
    d[0].held.borrow_mut().clear();
    d[0].delete("inbox/A.md");
    converge(&d);
    assert_eq!(d[1].names(), ["inbox/a.md", "inbox/b.md"]);
}

#[test]
fn conflict_copies_never_create_conflicts() {
    let d = pair(&[("inbox/b.md", "b"), (".titanium/conflicts/c1/other.md", "0")]);
    let copy = ".titanium/conflicts/c1/other.md";
    d[0].write(copy, "mac");
    d[1].write(copy, "win");
    converge(&d);
    assert_eq!(d[0].read(copy).as_deref(), Some("mac"));
    assert!(d[0].others().contains(&"win".to_string()));
    // Rozwiązany konflikt znika, a zmieniona kopia zostaje.
    d[0].delete(copy);
    d[1].write(copy, "win2");
    converge(&d);
    assert_eq!((d[0].read(copy).as_deref(), d[0].conflict_count()), (Some("win2"), 0));
}

#[test]
fn ambiguous_links_are_reported() {
    let d = pair(&[("inbox/b.md", "b"), ("projects/p/notes/turbo.md", "1"), ("projects/q/turbo.md", "1")]);
    d[0].write("projects/p/tasks/Turbo.md", "2");
    d[0].sync().unwrap();
    let report = d[1].sync().unwrap();
    assert_eq!(report.ambiguous, BTreeSet::from([p("projects/p/notes/turbo.md"), p("projects/p/tasks/Turbo.md")]));
}

#[test]
fn two_devices_record_the_same_conflict_separately() {
    let server = Shared::<Server>::default();
    let mut d = vec![Device::with_files("mac", &server, &[("inbox/x.bin", "0"), ("inbox/b.md", "b")])];
    d.extend([Device::new("win", &server), Device::new("linux", &server)]);
    converge(&d);
    d[0].write("inbox/x.bin", "mac");
    d[0].sync().unwrap();
    let sent = server.borrow().log.len();
    // Oba zapisują konflikt, zanim zobaczą kopię drugiego.
    for device in &d[1..] {
        device.write("inbox/x.bin", "inne");
        for step in 1.. {
            device.restart();
            device.faults.borrow_mut().crash_at = Some(step);
            assert!(device.sync().is_err());
            if device.conflict_count() == 1 {
                break;
            }
        }
        assert_eq!(server.borrow().log.len(), sent);
    }
    converge(&d);
    assert_eq!((d[0].others(), d[0].conflict_count()), (vec!["inne".to_string(); 2], 2));
    // Druga wersja i opis w każdym z dwóch folderów, bez dodatkowych kopii.
    let files = d[0].disk.borrow().keys().filter(|k| k.contains("/conflicts/")).count();
    assert_eq!(files, 4);
}

// --- Zabezpieczenia ---

#[test]
fn unseen_server_change_is_never_overwritten() {
    for (path, start, mac, win) in
        [("inbox/x.bin", "0", "mac", "win"), ("inbox/x.md", "1\n2\n3\n", "mac\n2\n3\n", "1\n2\nwin\n")]
    {
        let d = pair(&[(path, start), ("inbox/b.md", "b")]);
        d[0].write(path, mac);
        d[0].sync().unwrap();
        // Urządzenie wie o nowej wersji, ale nie może pobrać jej treści.
        let content = d[0].server.borrow_mut().blobs.remove(&blob(mac.as_bytes()).hash).unwrap();
        d[1].write(path, win);
        assert_eq!(problems(&d[1]).len(), 1);
        assert_eq!(d[1].read(path).as_deref(), Some(win));
        assert_eq!(d[0].server.borrow().current()[&p(path)].op.blob, Some(blob(mac.as_bytes())));
        d[0].server.borrow_mut().blobs.insert(blob(mac.as_bytes()).hash, content);
        converge(&d);
        assert!(d[0].can_recover(mac) && d[0].can_recover("win"));
    }
}

#[test]
fn file_missed_by_the_scan_is_not_deleted() {
    let d = pair(&[("inbox/a.md", "a"), ("inbox/b.md", "b")]);
    d[0].unseen.borrow_mut().insert("inbox/a.md".into());
    let report = d[0].sync().unwrap();
    assert_eq!((report.again, report.deleted_there), (true, 0));
    d[0].unseen.borrow_mut().clear();
    converge(&d);
    assert_eq!(d[1].names(), ["inbox/a.md", "inbox/b.md"]);
}

fn many(n: usize) -> Vec<(String, String)> {
    (0..n).map(|i| (format!("inbox/{i:02}.md"), format!("treść {i}"))).collect()
}

fn many_pair(n: usize) -> Vec<Device> {
    let files = many(n);
    pair(&files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>())
}

#[test]
fn mass_deletes_need_an_exact_approval() {
    let d = many_pair(30);
    (0..21).for_each(|i| d[0].delete(&format!("inbox/{i:02}.md")));
    let SyncResult::Paused(Paused::DeleteThere(paths)) = d[0].run(&Approval::default()).unwrap() else {
        panic!("bez pytania");
    };
    assert_eq!(paths.len(), 21);
    assert_eq!(d[0].server.borrow().files().len(), 31);
    // Kolejne usunięcie wymaga nowej zgody.
    let approval = Approval { delete_there: paths, ..Approval::default() };
    d[0].delete("inbox/25.md");
    assert!(matches!(d[0].run(&approval).unwrap(), SyncResult::Paused(_)));
    d[0].write("inbox/25.md", "treść 25");
    assert!(matches!(d[0].run(&approval).unwrap(), SyncResult::Done(_)));

    let SyncResult::Paused(Paused::DeleteHere(paths)) = d[1].run(&Approval::default()).unwrap() else {
        panic!("bez pytania");
    };
    assert_eq!((paths.len(), d[1].names().len()), (21, 30));
    converge(&d);
    assert_eq!(d[1].names().len(), 9);
}

#[test]
fn slow_mass_deletion_also_needs_approval() {
    let d = many_pair(30);
    let run = |d: &Device| d.run(&Approval::default()).unwrap();
    // Przebiegi w trakcie usuwania, także po ponownym uruchomieniu aplikacji.
    for i in 0..20 {
        d[0].delete(&format!("inbox/{i:02}.md"));
        assert!(matches!(run(&d[0]), SyncResult::Done(_)), "{i}");
        d[0].restart();
    }
    d[0].delete("inbox/20.md");
    let SyncResult::Paused(Paused::DeleteThere(paths)) = run(&d[0]) else {
        panic!("bez pytania");
    };
    assert_eq!(paths.len(), 1);
    assert_eq!(d[0].server.borrow().files().len(), 11);

    // Po zgodzie liczymy od nowa.
    let approval = Approval { delete_there: paths, ..Approval::default() };
    assert!(matches!(d[0].run(&approval).unwrap(), SyncResult::Done(_)));
    d[0].delete("inbox/21.md");
    assert!(matches!(run(&d[0]), SyncResult::Done(_)));
}

#[test]
fn slow_incoming_deletions_also_need_approval() {
    let d = many_pair(30);
    for i in 0..20 {
        d[0].delete(&format!("inbox/{i:02}.md"));
        d[0].sync().unwrap();
        assert!(matches!(d[1].run(&Approval::default()).unwrap(), SyncResult::Done(_)), "{i}");
        d[1].restart();
    }
    d[0].delete("inbox/20.md");
    d[0].sync().unwrap();
    assert!(matches!(d[1].run(&Approval::default()).unwrap(), SyncResult::Paused(Paused::DeleteHere(_))));
    assert_eq!(d[1].names().len(), 10);
}

#[test]
fn slow_moves_and_restored_files_are_not_a_mass_delete() {
    let d = many_pair(30);
    for (i, (name, content)) in many(30).into_iter().enumerate() {
        d[0].delete(&name);
        d.iter().for_each(|d| assert!(matches!(d.run(&Approval::default()).unwrap(), SyncResult::Done(_)), "{name}"));
        let back = if i % 2 == 0 { name.clone() } else { name.replace("inbox", "projects/nowy") };
        d[0].write(&back, content);
        d.iter().for_each(|d| assert!(matches!(d.run(&Approval::default()).unwrap(), SyncResult::Done(_)), "{name}"));
    }
    converge(&d);
}

#[test]
fn moving_a_folder_is_not_a_mass_delete() {
    let d = many_pair(30);
    for (name, content) in many(30) {
        d[0].delete(&name);
        d[0].write(&name.replace("inbox", "projects/nowy"), content);
    }
    for device in &d {
        assert!(matches!(device.run(&Approval::default()).unwrap(), SyncResult::Done(_)));
    }
    converge(&d);
}

#[test]
fn deleting_everything_asks_even_in_a_small_vault() {
    let d = pair(&[("inbox/a.md", "a"), ("inbox/b.md", "b")]);
    d[0].delete("inbox/a.md");
    d[0].delete("inbox/b.md");
    assert!(matches!(d[0].run(&Approval::default()).unwrap(), SyncResult::Paused(Paused::DeleteThere(_))));
    assert_eq!(d[0].server.borrow().files().len(), 3);
}

#[test]
fn missing_or_foreign_vault_stops_everything() {
    let d = pair(&[("inbox/a.md", "a")]);
    let before = d[0].server.borrow().log.len();
    let files = d[0].disk.borrow().clone();
    d[0].disk.borrow_mut().clear();
    assert!(matches!(d[0].sync(), Err(SyncError::BadVault(_))));
    d[0].write(VAULT_TOML, "uszkodzony");
    assert!(matches!(d[0].sync(), Err(SyncError::BadVault(_))));
    d[0].write(VAULT_TOML, TOML.replace("V1", "V2"));
    assert!(matches!(d[0].sync(), Err(SyncError::OtherVault)));
    assert_eq!(d[0].server.borrow().log.len(), before);
    *d[0].disk.borrow_mut() = files;
    converge(&d);
}

#[test]
fn foreign_settings_from_the_server_are_refused() {
    let d = pair(&[("inbox/a.md", "a")]);
    let foreign = TOML.replace("V1", "V2");
    {
        let mut server = d[0].server.borrow_mut();
        let path = p(VAULT_TOML);
        let op = Op {
            op_id: "zła".into(),
            parent: Some(server.current()[&path].version.clone()),
            path,
            blob: Some(blob(foreign.as_bytes())),
        };
        server.blobs.insert(op.blob.clone().unwrap().hash, foreign.into_bytes());
        let last = server.log.last().unwrap().version.clone();
        server.log.push(Entry::next(&last, op, "obcy", 0));
    }
    assert_eq!(problems(&d[0]).len(), 1);
    assert_eq!(d[0].read(VAULT_TOML).as_deref(), Some(TOML));
    // Nowe urządzenie nie zapisuje wtedy żadnego pliku.
    let new = Device::new("nowy", &d[0].server);
    assert!(matches!(new.sync(), Err(SyncError::BadVault(_))));
    assert!(new.disk.borrow().is_empty());
}

#[test]
fn bad_and_missing_content_skips_only_that_file() {
    let d = pair(&[("inbox/a.md", "a")]);
    for name in ["inbox/1.md", "inbox/2.bin", "inbox/3.bin", "inbox/4.md"] {
        d[0].write(name, name);
    }
    d[0].sync().unwrap();
    let good = d[0].server.borrow().blobs.clone();
    {
        let mut server = d[0].server.borrow_mut();
        server.blobs.insert(blob(b"inbox/1.md").hash, b"zepsute i za dlugie".to_vec());
        server.blobs.insert(blob(b"inbox/2.bin").hash, b"zepsute".to_vec());
        server.blobs.remove(&blob(b"inbox/3.bin").hash);
    }
    assert_eq!(problems(&d[1]).len(), 3);
    assert_eq!(d[1].names(), ["inbox/4.md", "inbox/a.md"]);
    d[0].server.borrow_mut().blobs = good;
    converge(&d);
}

#[test]
fn too_large_files_do_not_block_the_rest() {
    let d = pair(&[("inbox/a.md", "a")]);
    d[0].server.borrow_mut().max_size = Some(100);
    d[0].write("inbox/big.bin", "x".repeat(101));
    d[0].write("inbox/small.bin", "x");
    assert_eq!(problems(&d[0]), ["plik jest za duży"]);
    d[1].sync().unwrap();
    assert_eq!(d[1].names(), ["inbox/a.md", "inbox/small.bin"]);
    assert!(d[0].read("inbox/big.bin").is_some());
}

// --- Serwer odtworzony z kopii ---

#[test]
fn restored_server_pauses_and_gets_everything_back() {
    let d = pair(&[("inbox/a.md", "a"), ("inbox/b.md", "b")]);
    let backup = d[0].server.borrow().clone();
    d[0].write("inbox/a.md", "nowsze");
    d[0].delete("inbox/b.md");
    d[0].write("inbox/c.md", "c");
    d[0].sync().unwrap();
    d[1].sync().unwrap();

    *d[0].server.borrow_mut() = backup;
    let files = d[0].disk.borrow().clone();
    assert_eq!(d[0].run(&Approval::default()).unwrap(), SyncResult::Paused(Paused::HistoryMismatch));
    assert_eq!(*d[0].disk.borrow(), files);
    converge(&d);
    // Usunięty plik mógł wrócić, ale żadna treść nie zginęła.
    assert_eq!(d[1].names(), ["inbox/a.md", "inbox/b.md", "inbox/c.md"]);
    assert!(d[0].can_recover("nowsze"));
}

#[test]
fn tip_reveals_a_restore_that_the_cursor_misses() {
    let d = pair(&[("inbox/a.md", "a")]);
    let backup = d[0].server.borrow().clone();
    // Kursor zostaje sprzed kopii, ale serwer potwierdził nowszą wersję.
    d[0].write("inbox/mac.md", "mac");
    d[0].sync().unwrap();
    *d[0].server.borrow_mut() = backup;
    {
        let saved = d[0].saved.borrow();
        let state = saved.state.as_ref().unwrap();
        assert!(state.cursor.seq < state.tip.seq);
    }
    d[1].write("inbox/win.md", "win");
    d[1].sync().unwrap();
    assert_eq!(d[0].run(&Approval::default()).unwrap(), SyncResult::Paused(Paused::HistoryMismatch));
    converge(&d);
    assert_eq!(d[1].names(), ["inbox/a.md", "inbox/mac.md", "inbox/win.md"]);
}

#[test]
fn restore_between_pull_and_push_is_noticed() {
    let mut pauses = 0;
    for step in 1..60 {
        let d = pair(&[("inbox/a.md", "a")]);
        let backup = d[0].server.borrow().clone();
        d[0].write("inbox/b.md", "b");
        d[0].sync().unwrap();
        d[0].write("inbox/c.md", "c");
        let server = d[0].server.clone();
        d[0].restart();
        d[0].faults.borrow_mut().hook = Some((step, Box::new(move || *server.borrow_mut() = backup)));
        if let Ok(SyncResult::Paused(Paused::HistoryMismatch)) = d[0].run(&Approval::default()) {
            pauses += 1;
        }
        converge(&d);
        assert_eq!(d[1].names(), ["inbox/a.md", "inbox/b.md", "inbox/c.md"], "krok {step}");
    }
    assert!(pauses > 5);
}

#[test]
fn restore_between_batches_is_noticed() {
    // Więcej niż jedna paczka: druga nie może trafić do innej historii.
    let build = || {
        let d = pair(&[("inbox/a.md", "a")]);
        let backup = d[0].server.borrow().clone();
        (0..150).for_each(|i| d[0].write(&format!("inbox/{i}.bin"), format!("{i}")));
        d[0].restart();
        (d, backup)
    };
    let (clean, _) = build();
    clean[0].sync().unwrap();
    let steps = clean[0].faults.borrow().step;

    let (d, backup) = build();
    let server = d[0].server.clone();
    let restore = move || {
        let mut server = server.borrow_mut();
        assert_eq!(server.log.len() - backup.log.len(), 100);
        server.log = backup.log;
        // Po odtworzeniu inne urządzenie zdążyło wysłać tyle samo zmian. Bez
        // sprawdzenia `tip` druga paczka ukryłaby brak pierwszej.
        let content = server.blobs.keys().next().unwrap().clone();
        let size = server.blobs[&content].len() as u64;
        for i in 0..100 {
            let op = Op {
                op_id: format!("inne-{i}"),
                path: p(&format!("inbox/inne-{i}.bin")),
                parent: None,
                blob: Some(Blob { hash: content.clone(), size }),
            };
            let last = server.log.last().unwrap().version.clone();
            server.log.push(Entry::next(&last, op, "linux", 0));
        }
    };
    d[0].faults.borrow_mut().hook = Some((steps - 120, Box::new(restore)));
    assert_eq!(d[0].run(&Approval::default()).unwrap(), SyncResult::Paused(Paused::HistoryMismatch));
    converge(&d);
    assert_eq!(d[1].names().len(), 251);
}

// --- Utracone odpowiedzi ---

#[test]
fn lost_reply_does_not_repeat_the_operation() {
    let d = pair(&[("inbox/a.md", "a")]);
    let before = d[0].server.borrow().log.len();
    d[0].write("inbox/a.md", "b");
    // Awaria zaraz po przyjęciu operacji przez serwer.
    for step in 1.. {
        d[0].restart();
        d[0].faults.borrow_mut().crash_at = Some(step);
        let result = d[0].sync();
        assert!(matches!(
            result,
            Err(SyncError::Remote(RemoteError::Offline(_)) | SyncError::State(_) | SyncError::Files(_) | SyncError::BadVault(_))
        ));
        if d[0].server.borrow().log.len() > before {
            break;
        }
    }
    d[0].restart();
    // Plik zmienił się, zanim urządzenie poznało wynik.
    d[0].write("inbox/a.md", "c");
    d[0].sync().unwrap();
    converge(&d);
    assert_eq!(d[0].server.borrow().log.len(), before + 2);
    assert_eq!((d[1].read("inbox/a.md").as_deref(), d[1].conflict_count()), (Some("c"), 0));
}

#[test]
fn pairing_again_at_every_step_keeps_the_history() {
    for step in 1..80 {
        let mut d = pair(&[("inbox/a.md", "a"), ("inbox/b.md", "b")]);
        d[0].write("inbox/a.md", "nowe");
        d[0].delete("inbox/b.md");
        d[0].write("inbox/c.md", "c");
        d[0].restart();
        d[0].faults.borrow_mut().crash_at = Some(step);
        let _ = d[0].sync();
        d[0].pair_again("mac2");
        // Bez ponownego łączenia vaulta: usunięcie nadal jest usunięciem.
        converge(&d);
        assert_eq!((d[1].names(), d[1].conflict_count()), (vec!["inbox/a.md".into(), "inbox/c.md".into()], 0));
        assert_eq!(d[1].read("inbox/a.md").as_deref(), Some("nowe"));
    }
}

// --- Awaria i edycja w każdym kroku ---

/// Wszystkie rodzaje zmian naraz. Pierwsze urządzenie już je wysłało.
fn busy() -> Vec<Device> {
    let d = pair(&[
        ("projects/p/merge.md", NOTE),
        ("projects/p/conflict.md", "0\n"),
        ("inbox/photo.bin", "0"),
        ("inbox/deleted-mac.md", "0"),
        ("inbox/deleted-win.md", "0"),
        ("inbox/deleted-both.md", "0"),
        ("inbox/edit-delete.md", "0"),
        ("inbox/delete-edit.md", "0"),
        ("inbox/Case.md", "0"),
    ]);
    d[0].write("projects/p/merge.md", NOTE.replace("nowe", "mac-1"));
    d[1].write("projects/p/merge.md", NOTE.replace("\nC\n", "\nwin-1\n"));
    for (device, tag) in d.iter().zip(["mac", "win"]) {
        device.write("projects/p/conflict.md", format!("{tag}-2\n"));
        device.write("inbox/photo.bin", format!("{tag}-3"));
        device.write("inbox/new.md", format!("{tag}-4"));
        device.write(&format!("inbox/only-{tag}.md"), format!("{tag}-5"));
        device.delete("inbox/deleted-both.md");
        device.delete(&format!("inbox/deleted-{tag}.md"));
    }
    d[0].write("inbox/edit-delete.md", "mac-6");
    d[1].delete("inbox/edit-delete.md");
    d[1].write("inbox/delete-edit.md", "win-6");
    d[0].delete("inbox/delete-edit.md");
    d[1].delete("inbox/Case.md");
    d[1].write("inbox/case.md", "win-7");
    d[0].write("inbox/Clash.md", "mac-8");
    d[1].write("inbox/clash.md", "win-8");
    d[0].sync().unwrap();
    d
}

fn markers() -> impl Iterator<Item = String> {
    ["mac", "win"].into_iter().flat_map(|t| (1..=8).map(move |i| format!("{t}-{i}"))).filter(|m| m != "mac-7")
}

#[test]
fn crash_at_every_step_loses_and_duplicates_nothing() {
    let clean = busy();
    clean[1].restart();
    clean[1].sync().unwrap();
    let steps = clean[1].faults.borrow().step;
    converge(&clean);
    let expected = clean[0].disk.borrow().clone();
    assert!(steps > 100, "{steps}");

    for step in 1..=steps {
        let d = busy();
        d[1].restart();
        d[1].faults.borrow_mut().crash_at = Some(step);
        let _ = d[1].sync();
        for m in markers().filter(|m| m.starts_with("win")) {
            assert!(d[1].can_recover(&m), "krok {step}: zginęło {m}");
        }
        converge(&d);
        let disk = d[0].disk.borrow();
        assert_eq!(disk.keys().collect::<Vec<_>>(), expected.keys().collect::<Vec<_>>(), "krok {step}");
        assert!(*disk == expected, "krok {step}: inny wynik");
    }
}

#[test]
fn crash_at_every_step_of_joining() {
    let build = || {
        let server = Shared::<Server>::default();
        let mac = Device::with_files("mac", &server, &[("inbox/a.md", "mac-1"), ("inbox/b.md", "mac-2"), ("inbox/s.md", "x")]);
        mac.sync().unwrap();
        let win = Device::with_files("win", &server, &[("inbox/a.md", "win-1"), ("inbox/c.md", "win-2"), ("inbox/s.md", "x")]);
        vec![mac, win, Device::new("nowy", &server)]
    };
    for device in [1, 2] {
        for step in 1..150 {
            let d = build();
            d[device].restart();
            d[device].faults.borrow_mut().crash_at = Some(step);
            let _ = d[device].sync();
            converge(&d);
            assert_eq!(d[2].names(), ["inbox/a.md", "inbox/b.md", "inbox/c.md", "inbox/s.md"], "krok {step}");
            assert_eq!((d[0].others(), d[0].conflict_count()), (vec!["win-1".to_string()], 1), "krok {step}");
        }
    }
}

#[test]
fn user_edit_at_every_step_is_never_overwritten() {
    let clean = busy();
    clean[1].restart();
    clean[1].sync().unwrap();
    let steps = clean[1].faults.borrow().step;
    let targets = [
        "projects/p/merge.md",
        "projects/p/conflict.md",
        "inbox/photo.bin",
        "inbox/new.md",
        "inbox/deleted-mac.md",
        "inbox/edit-delete.md",
        "inbox/only-mac.md",
        "inbox/clash.md",
    ];
    for step in 1..=steps {
        for (i, target) in targets.into_iter().enumerate() {
            // Domyślnie w każdym kroku jeden z plików, w długiej serii wszystkie.
            if long_run().is_none() && step % targets.len() != i {
                continue;
            }
            let d = busy();
            d[1].restart();
            let disk = Rc::clone(&d[1].disk);
            let edit = move || {
                // Na macOS i Windows zapis trafi do pliku o tej samej nazwie.
                let mut disk = disk.borrow_mut();
                let same = disk.keys().find(|k| crate::path::key(k) == target).cloned();
                disk.insert(same.unwrap_or(target.into()), b"ostatnia-zmiana\n".to_vec());
            };
            d[1].faults.borrow_mut().hook = Some((step, Box::new(edit)));
            let _ = d[1].sync();
            assert!(d[1].can_recover("ostatnia-zmiana"), "krok {step}, {target}");
            // Najwyżej ta jedna treść mogła zostać zastąpiona przez użytkownika.
            converge(&d);
            assert!(d[0].can_recover("ostatnia-zmiana"), "krok {step}, {target}");
        }
    }
}

// --- Losowe symulacje ---

const PATHS: [&str; 12] = [
    "inbox/a.md",
    "inbox/A.md",
    "inbox/b.bin",
    "inbox/dane",
    "inbox/dane/x.md",
    "projects/p/project.md",
    "projects/p/notes/x.md",
    "projects/p/tasks/x.md",
    "projects/p/plan.canvas",
    "projects/q/c.txt",
    "projects/q/d.md",
    "AGENTS.md",
];

/// Losowa zmiana wprowadzona przez użytkownika, z unikalnym znacznikiem.
fn random_edit(rng: &mut Rng, device: &Device, marker: &str) {
    let path = PATHS[rng.below(PATHS.len())];
    let exists = device.read(path);
    // Prawdziwy dysk nie pozwoli na kolizję nazw.
    let mut names = crate::names::Names::default();
    device.disk.borrow().keys().for_each(|k| names.insert(&p(k)));
    match (exists, rng.below(10)) {
        (Some(_), 0 | 1) => device.delete(path),
        (Some(old), 2 | 3) => {
            let target = PATHS[rng.below(PATHS.len())];
            names.remove(&p(path));
            if names.clash(&p(target)).is_none() && !names.taken(&p(target)) {
                device.delete(path);
                device.write(target, old);
            }
        }
        (Some(old), _) if old.contains('\n') => {
            let mut lines: Vec<String> = old.lines().map(String::from).collect();
            let at = rng.below(lines.len() + 1);
            match rng.below(3) {
                0 if at < lines.len() => lines[at] = marker.into(),
                1 if at < lines.len() => drop(lines.remove(at)),
                _ => lines.insert(at, marker.into()),
            }
            device.write(path, lines.join("\n") + "\n");
        }
        (Some(_), _) => device.write(path, marker),
        (None, kind) if names.clash(&p(path)).is_none() => {
            let text = format!("{marker}\n1\n2\n3\n4\n5\n6\n");
            let note = format!("---\nid: {}\ntype: note\ntitle: {marker}\n---\n{text}", rng.below(3));
            device.write(path, [marker.to_string(), text, note][kind % 3].as_bytes());
        }
        _ => {}
    }
}

fn found_markers(device: &Device) -> BTreeSet<String> {
    let disk = device.disk.borrow();
    let text = disk.values().map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("\n");
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() == 10 && w.starts_with("zmiana"))
        .map(String::from)
        .collect()
}

fn simulate(seed: u64) {
    let mut rng = Rng(seed);
    let server = Shared::<Server>::default();
    let mut devices = vec![Device::with_files("mac", &server, &[("inbox/a.md", "1\n2\n3\n4\n5\n6\n")])];
    devices[0].sync().unwrap();
    devices.push(Device::new("win", &server));
    if rng.below(2) == 0 {
        devices.push(Device::with_files("linux", &server, &[("inbox/a.md", "1\n2\nX\n"), ("inbox/z.md", "z")]));
    }
    let mut backup = None;
    for i in 0..60 {
        let device = &devices[rng.below(devices.len())];
        if rng.below(3) > 0 {
            // Na puste urządzenie trzeba najpierw pobrać vault.
            if device.read(VAULT_TOML).is_some() {
                random_edit(&mut rng, device, &format!("zmiana{i:04}"));
            }
            continue;
        }
        device.restart();
        match rng.below(4) {
            0 => device.faults.borrow_mut().crash_at = Some(1 + rng.below(80)),
            1 => device.faults.borrow_mut().flaky = Some((2 + rng.below(12), rng.clone())),
            _ => {}
        }
        let before = found_markers(device);
        let result = device.sync();
        for marker in before {
            assert!(device.can_recover(&marker), "ziarno {seed}, krok {i}: zginęło {marker} ({result:?})");
        }
        if let Ok(report) = &result {
            assert!(!report.again, "ziarno {seed}, krok {i}: {report:?}");
        }
        // Co kilka symulacji serwer wraca raz do starszej kopii, ale bez utraty treści,
        // żeby nadal można było sprawdzić, czy klient niczego nie zgubił.
        if seed.is_multiple_of(4) && i == 20 {
            backup = Some(server.borrow().log.clone());
        }
        if i > 40 {
            if let Some(log) = backup.take() {
                server.borrow_mut().log = log;
            }
        }
    }
    converge(&devices);
}

#[test]
fn random_simulations_converge_without_losing_edits() {
    for seed in 0..long_run().unwrap_or(300) {
        let result = std::panic::catch_unwind(|| simulate(seed));
        assert!(result.is_ok(), "nie przeszła symulacja z ziarnem {seed}");
    }
}

// --- Prawdziwy dysk ---

mod on_disk {
    use super::*;
    use crate::disk::{DiskFs, MAX_FILE_SIZE};
    use crate::store::DiskStore;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::{atomic::AtomicBool, Arc};

    struct DiskDevice {
        base: PathBuf,
        id: &'static str,
        server: Shared<Server>,
    }

    impl DiskDevice {
        fn vault(&self) -> PathBuf {
            self.base.join(self.id).join("vault")
        }

        /// Za każdym razem wszystko od nowa, jak po uruchomieniu aplikacji.
        fn sync(&self) -> crate::Report {
            let dir = self.base.join(self.id);
            fs::create_dir_all(self.vault()).unwrap();
            let mut disk = DiskFs::new(self.vault(), dir.join("recovery"), Arc::default(), MAX_FILE_SIZE).unwrap();
            let mut store = DiskStore::open(dir.join("state")).unwrap();
            let mut remote = MemRemote {
                server: self.server.clone(),
                device: self.id.into(),
                faults: Shared::default(),
                saved: None,
            };
            let vault_id = self.server.borrow().vault_id.clone();
            crate::connect(&mut store, &vault_id, self.id).unwrap();
            let mut approval = Approval::default();
            loop {
                match crate::sync(&mut disk, &mut remote, &mut store, &approval, &AtomicBool::new(false)).unwrap() {
                    SyncResult::Done(report) => return report,
                    SyncResult::Paused(Paused::Join { kind, .. }) => approval.join = Some(kind),
                    other => panic!("{other:?}"),
                }
            }
        }
    }

    fn copy_dir(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_dir(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    #[test]
    fn example_vault_syncs_between_two_folders() {
        let base = std::env::temp_dir().join(format!("tw-sync-{}", ulid::Ulid::new()));
        let server = Shared::<Server>::default();
        let device = |id| DiskDevice { base: base.clone(), id, server: server.clone() };
        let (mac, win) = (device("mac"), device("win"));
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/vault");
        copy_dir(&example, &mac.vault());
        server.borrow_mut().vault_id = titanium_core::Vault::open(mac.vault()).unwrap().config().id.clone();

        let report = mac.sync();
        assert_eq!((report.problems, report.again), (vec![], false));
        assert_eq!(report.uploaded, server.borrow().files().len());
        let report = win.sync();
        assert_eq!((report.problems, report.downloaded), (vec![], server.borrow().files().len()));

        // Drugi folder jest poprawnym vaultem z tymi samymi obiektami.
        let scan = |d: &DiskDevice| titanium_core::Vault::open(d.vault()).unwrap().scan().unwrap();
        assert!(scan(&win).errors.is_empty());
        assert_eq!(scan(&win).objects.len(), scan(&mac).objects.len());

        // Edycja różnych części tej samej notatki, usunięcie i konflikt.
        let project = "projects/e36/project.md";
        let original = fs::read_to_string(mac.vault().join(project)).unwrap();
        let titled = original.replacen("\ntitle:", "\ncolor: srebrny\ntitle:", 1);
        assert_ne!(titled, original);
        fs::write(mac.vault().join(project), titled).unwrap();
        fs::write(win.vault().join(project), format!("{original}\nDopisek\n")).unwrap();
        fs::write(mac.vault().join("AGENTS.md"), "mac").unwrap();
        fs::write(win.vault().join("AGENTS.md"), "win").unwrap();
        mac.sync();
        let report = win.sync();
        assert_eq!((report.merged.len(), report.conflicts.len()), (1, 1));
        mac.sync();
        for d in [&mac, &win] {
            let merged = fs::read_to_string(d.vault().join(project)).unwrap();
            assert!(merged.contains("color: srebrny") && merged.ends_with("Dopisek\n"));
            assert_eq!(fs::read_to_string(d.vault().join("AGENTS.md")).unwrap(), "mac");
            assert!(titanium_core::Vault::open(d.vault()).unwrap().scan().unwrap().errors.is_empty());
            assert_eq!(d.sync(), crate::Report::default());
        }
        // Zastąpione wersje są w folderze odzyskiwania.
        let recovery = fs::read_dir(base.join("win/recovery")).unwrap();
        let recovered: Vec<_> = recovery.map(|e| fs::read_to_string(e.unwrap().path()).unwrap()).collect();
        assert!(recovered.contains(&"win".to_string()));
        fs::remove_dir_all(base).unwrap();
    }
}
