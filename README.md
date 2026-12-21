<p align="center">
  <img src="ui/public/logo.svg" width="88" alt="TitaniumWorkshop logo" />
</p>

<h1 align="center">TitaniumWorkshop</h1>

<p align="center">
  <strong>Plan, manage and document any project, from a car build to a trip.</strong><br/>
  Tasks, notes, budget and boards in one offline app. Your data stays in plain Markdown files you own.
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: AGPL-3.0" src="https://img.shields.io/badge/license-AGPL--3.0-46658f"></a>
  <img alt="Status: alpha" src="https://img.shields.io/badge/status-alpha-c08a2e">
  <img alt="Rust" src="https://img.shields.io/badge/core-Rust-5f6872">
  <img alt="Tauri 2" src="https://img.shields.io/badge/desktop-Tauri%202-5f6872">
  <img alt="Svelte 5" src="https://img.shields.io/badge/ui-Svelte%205-5f6872">
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-5f6872">
</p>

<p align="center">
  <a href="#download"><strong>Download</strong></a> ·
  <a href="#features">Features</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="#vault-format">Vault format</a> ·
  <a href="#roadmap">Roadmap</a> ·
  <a href="#contributing">Contributing</a>
</p>

<p align="center">
  <img src=".github/assets/screenshots/overview.webp" alt="Project overview: assumptions, modules, budget and regions of an example car build" width="900" />
</p>

> **Status:** alpha. The app and sync are in daily use, but expect rough edges. Your data stays in plain Markdown files that you can always open without the app. The interface is in English and Polish: it follows your system language, and you can change it in Settings.

## Download

Installers for macOS (Apple Silicon and Intel), Windows (64-bit and 32-bit) and Linux are on the [Releases](https://github.com/zer02dev/TitaniumWorkshop/releases) page. They are not signed with a paid certificate, so the system warns you the first time:

- **macOS:** open the app once, then go to *System Settings → Privacy & Security* and click *Open Anyway*. If macOS says the app is damaged, run `xattr -dr com.apple.quarantine /Applications/TitaniumWorkshop.app`.
- **Windows:** if SmartScreen appears, click *More info → Run anyway*.
- **Linux:** use the `.deb`, `.rpm` or `.AppImage` file.

The app checks for a new version at startup and asks before installing it. Updates are signed with the project's own key, and the app saves your open changes before it restarts. On Linux this works for the AppImage; with `.deb` or `.rpm`, install the new package yourself.

To sync between computers, [install the server](deploy/README.md#quick-install) on an always-on Linux machine.

**Android** (early preview, Android 10 or newer, arm64): download `TitaniumWorkshop_<version>_android.apk` from the release and open it; Android asks once to allow installs from your browser or file manager. To get updates, add the app in [Obtainium](https://obtainium.imranr.dev/) with the source `github.com/zer02dev/TitaniumWorkshop` and the APK filter `\.apk$`. Otherwise, install each new APK over the old one. The phone app syncs with your server like a laptop does, over your home network or your own VPN. On a phone, vaults live in the app's private storage, so a vault that isn't linked to a server is deleted when you uninstall the app and no backup includes it.

## Why

Whether you are building a car, renovating a kitchen or planning a trip, the details quickly end up all over the place. Notes are scattered, costs live in a spreadsheet, the reasons behind decisions get lost, and the tool owns your data.

TitaniumWorkshop keeps each project together:

- **Project → Region → Module.** Split a project into regions that suit it: *Engine* and *Suspension* for a car build, or *Route* and *Accommodation* for a trip. Every region has the same modules, such as tasks, notes, planning and budget, so everything about one area is in one place. Hide the modules you don't need in the vault settings.
- **A starting point for different projects.** Built-in region categories cover cars, travel, home renovation, woodworking, electronics, apps and websites, events and learning. Edit them or add your own.
- **Assumptions first.** Goals, constraints and decisions (with the options you rejected and why) sit at the top of every project and region, so you can always check a plan against what you set out to do. Changing an assumption keeps the old version, so the history of decisions is never lost.
- **Plain files, no lock-in.** Every task, note, part or log entry is a Markdown file with YAML frontmatter. Open the folder in Finder, edit it in Obsidian, sync it however you like, or point your own AI assistant at it.

## Features

<table>
  <tr>
    <td width="50%"><img src=".github/assets/screenshots/tasks.webp" alt="Tasks on a Kanban board" /><br/><sub><b>Tasks.</b> Kanban board or list, due dates and checklists.</sub></td>
    <td width="50%"><img src=".github/assets/screenshots/notes.webp" alt="Note with a table, a callout and a formula" /><br/><sub><b>Notes.</b> Tables, callouts, formulas and links, saved as Markdown.</sub></td>
  </tr>
  <tr>
    <td><img src=".github/assets/screenshots/plans.webp" alt="Plan comparing variants" /><br/><sub><b>Planning.</b> Compare variants, record the decision, turn steps into tasks.</sub></td>
    <td><img src=".github/assets/screenshots/canvas.webp" alt="Canvas board with cards and arrows" /><br/><sub><b>Canvas.</b> Boards with cards, linked objects and photos, in JSON Canvas.</sub></td>
  </tr>
  <tr>
    <td><img src=".github/assets/screenshots/parts.webp" alt="Parts table with statuses and totals" /><br/><sub><b>Parts.</b> Bill of materials with prices, shops and statuses.</sub></td>
    <td><img src=".github/assets/screenshots/budget.webp" alt="Budget with expenses and limits" /><br/><sub><b>Budget.</b> Expenses, limits and a forecast with parts still to buy.</sub></td>
  </tr>
  <tr>
    <td><img src=".github/assets/screenshots/specs.webp" alt="Spec cards with torque values and fluids" /><br/><sub><b>Specs.</b> Torque settings, fluids and codes on readable cards.</sub></td>
    <td><img src=".github/assets/screenshots/files.webp" alt="Photo with markers and captions" /><br/><sub><b>Files.</b> Photos and PDFs with markers, bookmarks and search.</sub></td>
  </tr>
</table>

<details>
<summary><b>All modules in detail</b></summary>

| Module | What it does |
| --- | --- |
| **Tasks** | Kanban board and list with drag and drop, due dates, checklists stored as Markdown, rich-text notes |
| **Notes** | Full-page rich-text editor with tables, callouts, photos, LaTeX formulas and Obsidian-style `[[links]]` |
| **Planning** | Idea → research → decision → planned. Compare variants (cost, pros, cons, links), record the decision as an assumption, turn steps into tasks in one click |
| **Parts** | Bill of materials with part numbers, shops, unit price × quantity, statuses from planned to fitted, totals for spent and still to buy |
| **Log** | Project log on a timeline grouped by month, working hours, photos with full-screen preview |
| **Specs** | Cheat sheet for key values, such as torque settings, fluids, clearances and codes, on large, readable cards; click a value to copy it |
| **Budget** | Expenses with receipt photos, region and project limits with warnings, forecast including parts still to buy |
| **Canvas** | Boards with cards, linked tasks and parts, photos, links and groups connected by arrows; stored as [JSON Canvas](https://jsoncanvas.org), so they open in Obsidian too |
| **Files** | Photos, PDFs, text files and Word documents, organized in folders. Zoom with scroll or trackpad gestures. Photos and PDFs get colored X markers with captions; PDFs also have bookmarks and full-text search |

</details>

Across all modules:

- **Linked knowledge.** Type `[[` to link any task, note, part, plan or spec, or a file or folder from the Files module. Every object shows what links to it ("Mentioned in").
- **Rich editor, plain Markdown.** Bold, lists, tables, Obsidian callouts (`> [!warning]`), LaTeX formulas (`$...$` and `$$...$$`, rendered offline by [KaTeX](https://katex.org)) and image embeds (`![[photo.jpg]]`) are written back as standard, Obsidian-compatible Markdown. Opening a file never rewrites it.
- **Photos everywhere.** Paste, drag and drop or pick files; they are stored next to your data in the vault.
- **Markers that leave your files alone.** Titles, markers and bookmarks are saved as Markdown next to the photo or PDF, which is never modified. Text files (`.txt`, `.md`, `.csv`, `.log`) are edited in the app. Word documents (`.docx`) have a simplified read-only preview and open in your default app for editing. PDFs work offline thanks to [PDF.js](https://mozilla.github.io/pdf.js/), and Word previews use [Mammoth](https://github.com/mwilliamson/mammoth.js).
- **Search everything.** `Cmd/Ctrl+K` searches titles and text across all projects, ignoring case and diacritics, and jumps to projects, regions or commands.
- **Make it yours.** Rename projects and regions without breaking links, pick a project icon, and choose which modules to show in each vault.
- **Quick to use.** Right-click (or two-finger click) for a context menu, and collapse the sidebar to icons with `Cmd/Ctrl+\`.
- **Optional self-hosted sync.** Pair the app with your own server, preview the first sync, and resolve conflicts side by side. Large deletions need your approval, and folders in iCloud or another known sync service are refused. A server panel lets admins manage devices, browse file history, restore earlier versions and check the server's status. The server installs with [one script](deploy/README.md#quick-install).
- **Built-in MCP server.** Let Claude or another local MCP client work with one vault. Access is off by default, and reading and writing have separate switches in Settings. AI tools can search, read, summarize budgets, and create or edit objects and Canvas boards, with new cards placed automatically. They cannot delete files, or remove or move cards on a board. Data the assistant reads is sent to its provider unless the model runs locally.
- **Live folder updates.** Changes made outside the app (iCloud, Obsidian, an editor, an AI agent) show up immediately.
- **Safe by design.** Atomic writes, deleted items go to a trash folder, unknown frontmatter fields are preserved, paths can never escape the vault.

## How it works

```
                 +-------------------------------+
                 |   UI  (Svelte 5, TypeScript)  |
                 +---------------+---------------+
                                 | Tauri commands
                 +---------------v---------------+
                 |   Desktop app  (Tauri 2)      |  folder watcher
                 +---------------+---------------+
                                 |
                 +---------------v---------------+
                 |   titanium-core  (Rust)       |  objects, links, attachments
                 +---------------+---------------+
                                 |
                 +---------------v---------------+
                 |   Your vault: Markdown + YAML |  iCloud / Git / ...
                 +-------------------------------+
```

- **`crates/core`** has no UI or Tauri dependencies. It parses and writes objects, resolves links and backlinks and stores attachments, so the same code can later power a sync server, a CLI or a WebAssembly build.
- **`crates/sync`** is the sync engine: three-way merging, conflict copies and crash-safe state, tested against an in-memory server.
- **`crates/mcp`** is the local MCP server. AI clients start the app binary with the `mcp` option and talk to it over stdin/stdout, without a window or open port. Permission is checked on every call, writes need the version returned by the last read or save, and a lock file keeps the app, sync and MCP from writing at the same time.
- **`crates/server`** and **`crates/client`** are the sync server (Linux and macOS) and its HTTPS client. The server keeps every file version and an append-only log in SQLite, and devices trust it by its pinned key instead of a domain. The client also runs the app's background sync. Device tokens are kept only in the system password store. See [`deploy`](deploy/README.md) for the container setup.
- **`app`** is a thin Tauri layer: it exposes the core as commands and watches the vault folder for changes.
- **`ui`** is a Svelte 5 single-page app. It also runs in a plain browser with an in-memory demo backend, which is handy for UI work.

## Build from source

### Prerequisites

- [Rust](https://rustup.rs) (stable)
- [Node.js](https://nodejs.org) 20 or newer
- Platform dependencies for Tauri: Xcode Command Line Tools on macOS, [WebKitGTK and friends](https://tauri.app/start/prerequisites/) on Linux, WebView2 and the MSVC build tools on Windows

### Run the desktop app

```bash
git clone https://github.com/zer02dev/TitaniumWorkshop.git
cd TitaniumWorkshop
npm install
npm run tauri dev
```

On first launch the app asks for a name and a location for your vault, the folder that holds your data. iCloud Drive is suggested when it is available. The app remembers your vaults, so you can switch between them or add another one from the sidebar.

To explore the app with sample data, choose "Open existing vault" and pick `examples/vault`. It contains one example project, an E36 turbo build with tasks, plans, parts, log entries, specs and a budget. The Rust tests use the same folder as a fixture, so restore it with `git checkout examples/vault` after experimenting.

### Run on Android

You need, in addition to the above: JDK 17 or newer, the Android SDK (`platform-tools`, `platforms;android-37.0`, `build-tools;37.0.0`) and NDK r29, and the Rust targets from `rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android`. Android Studio is optional: on macOS, `brew install --cask android-commandlinetools` and `sdkmanager` are enough. Point Tauri at them:

```bash
export ANDROID_HOME=/opt/homebrew/share/android-commandlinetools
export NDK_HOME=$ANDROID_HOME/ndk/29.0.14206865
```

Turn on USB debugging on the phone (Settings → About phone → tap the build number 7 times, then Developer options → USB debugging), connect it and allow the computer. Then build and install a debug APK:

```bash
npm run tauri android build -- --debug --apk --target aarch64
adb install -r app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
```

Update *Android System WebView* in the Play Store first: the app's interface runs in it. To pair, open Server → Add device in the desktop app and scan the QR code from the phone's sync screen.

A debug build and a release build are signed with different keys, so Android won't install one over the other. Switching between them means uninstalling the app, which deletes its local data, including vaults that haven't synced to the server yet. The Android project lives in `app/gen/android` (app ID `app.titaniumworkshop`, version code `major×10000 + minor×100 + patch`).

### Signing the Android app

Release APKs are signed with the project's own key. Android installs an update only if it is signed with the same key as the installed app, so **if the keystore or its passwords are lost, nobody can update the app any more**: every user would have to uninstall it (losing unsynced local data) and install a new one. Keep a copy of the `.jks` file and both passwords in your password manager and another one offline (for example on a USB stick in a drawer).

Create the key once, on your own computer (it asks for the passwords; use a long one):

```bash
keytool -genkeypair -v -keystore titaniumworkshop-release.jks -storetype PKCS12 -alias titaniumworkshop -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=TitaniumWorkshop"
```

Then add four secrets in the repository's *Settings → Secrets and variables → Actions*:

| Secret | Value |
| --- | --- |
| `ANDROID_KEYSTORE` | the file in base64: `base64 -i titaniumworkshop-release.jks \| pbcopy` on macOS, `base64 -w0 titaniumworkshop-release.jks` on Linux |
| `ANDROID_KEYSTORE_PASSWORD` | the keystore password |
| `ANDROID_KEY_ALIAS` | `titaniumworkshop` (the `-alias` above) |
| `ANDROID_KEY_PASSWORD` | the key password (with PKCS12, the same as the keystore password) |

To build a signed release APK locally, set `ANDROID_KEYSTORE_PATH` (the path to the `.jks` file) and the three other variables with the same names as the secrets, then run `npm run tauri android build -- --apk --target aarch64`. Without them the release APK is unsigned and won't install.

### Other commands

| Command | Purpose |
| --- | --- |
| `cargo test --workspace` | Run the Rust tests (on Windows, add `--exclude titanium-server`) |
| `deploy/check.sh` | Run the server checks and save the tested image (macOS or Linux, needs Docker); add `--cpu` for the slow test on an emulated Core 2 Duo |
| `npm run check` | Type-check the UI |
| `npm run dev` | Run only the UI in a browser, with demo data |
| `npm run screenshots` | Retake the README screenshots from the demo UI (needs `npm run dev` and Google Chrome) |
| `npm run tauri build` | Build an installer for the current platform |

### Releasing

1. Set the new version in `app/tauri.conf.json`, `package.json` and `Cargo.toml` (`[workspace.package]`), then run `cargo check` and `npm install` so the lock files follow.
2. Rename `## Unreleased` in [CHANGELOG.md](CHANGELOG.md) to `## <version>` (or add that section). It becomes the text in the app's update window and the start of the release description; the rest of the description (download table, first launch) comes from [.github/release-footer.md](.github/release-footer.md). Check it with `scripts/release-notes.sh <version>`.
3. Commit, then push a tag: `git tag v<version> && git push origin main v<version>`.
4. GitHub Actions builds the installers and the signed Android APK into a draft release, and a new server image if the server changed. Publish the draft when it looks right; only then do apps see the update. If the Android build fails, the desktop release is still finished, and the run's last job fails with a "missing APK" error: re-run the `android` job and then `finish`, or remove the Android line from the description before publishing.

## Vault format

A vault is an ordinary folder:

```
my-vault/
├── .titanium/vault.toml          vault id and settings
├── AGENTS.md                     format description for AI assistants
└── projects/
    └── e36/
        ├── project.md
        ├── assumptions/          project-wide goals, constraints, decisions
        └── regions/
            └── engine/
                ├── region.md
                ├── assumptions/  plans/  tasks/  notes/
                ├── parts/  log/  specs/  expenses/
                ├── canvases/     boards (.canvas, JSON Canvas)
                ├── file-notes/   titles, markers and bookmarks for files
                ├── documents/    the Files module, with subfolders
                └── files/        attachments of notes, logs and boards
```

Every object is a Markdown file with YAML frontmatter:

```markdown
---
id: 01JDA00000000000000000T002
type: task
title: Fit the turbo
status: w-trakcie
due: 2026-12-15
parts: ['[[turbo-gt2860]]']
plan: '[[turbo-vs-supercharger]]'
---

- [x] Remove the old manifold
- [ ] Fit the turbo
- [ ] Connect oil and coolant lines

> [!warning] Before fitting
> Check shaft play on the turbo.
```

- The `id` is a stable ULID; renaming a file never breaks anything.
- File names are unique within a project, so `[[file-name]]` links are unambiguous, exactly like in Obsidian.
- Fields the app does not know about are kept untouched.

The sample vault's [`AGENTS.md`](examples/vault/AGENTS.md) documents every object type and field. It is also what an AI assistant should read before editing a vault.

> The sample vault in `examples/vault` is in Polish, and so are the status values in the file format (such as `do-zrobienia`). The app shows them in your interface language. The browser demo (`npm run dev`) uses English data.

## Roadmap

- [x] Rust core: objects, safe writes, trash, links and backlinks, attachments
- [x] Desktop app with live folder watching
- [x] Modules: tasks, notes, planning, parts, log, specs, budget
- [x] Rich Markdown editor: tables, callouts, wiki links, image embeds, LaTeX formulas
- [x] Global search and command palette (`Cmd/Ctrl+K`)
- [x] Create, archive, restore and delete projects and regions
- [x] Self-hosted sync with `titanium-server`
- [x] Server management panel in the app
- [x] Built-in MCP server so AI assistants can query and update a vault safely
- [x] Canvas boards in the JSON Canvas format
- [x] Files with folders, markers, bookmarks and PDF search
- [x] Editable design assumptions with version history
- [x] Region categories for different kinds of projects
- [ ] Mobile companion for quick capture and photos
- [ ] Custom object types and project templates

## Contributing

Issues and pull requests are welcome. Before opening a larger pull request, please open an issue to discuss the change.

1. Fork the repository and create a branch.
2. Make your change and keep it focused.
3. Run `cargo test --workspace` and `npm run check`.
4. Open a pull request describing what changed and why.

To report a security problem, please follow the [security policy](SECURITY.md) instead of opening an issue.

## License

TitaniumWorkshop is licensed under the [GNU Affero General Public License v3.0](LICENSE) or later.
