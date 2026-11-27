<p align="center">
  <img src="ui/public/logo.svg" width="96" alt="TitaniumWorkshop" />
</p>

<h1 align="center">TitaniumWorkshop</h1>

<p align="center">
  Planowanie, organizacja i dokumentacja projektów technicznych, na start budowy aut.<br/>
  Local-first · dane w otwartym formacie Markdown · open-source.
</p>

<p align="center">⚡ Built with Rust + Tauri + Svelte</p>

---

> **Status:** wczesny etap (v0.1 w budowie). Szczegóły w [docs/SPEC.md](docs/SPEC.md).

## Idea

- **Projekt → Region → Panel**: np. *E36 → Silnik → Planowanie, Zadania, Notatki, Części…*
- **Założenia projektowe**: cele, ograniczenia, decyzje z uzasadnieniem i historią zmian.
- **Wszystko jest plikiem `.md`** z frontmatterem YAML. Folder możesz otworzyć w Finderze, w Obsidianie albo dać do niego dostęp swojemu AI.
- **Sync po Twojemu**: przez iCloud Drive / Dropbox / Syncthing albo (wkrótce) przez własny serwer.

## Struktura repo

```
crates/core/     Rdzeń w Ruście: model obiektów, format plików, vault
app/             Aplikacja desktopowa (Tauri 2)
ui/              Interfejs (Svelte 5 + TypeScript)
examples/vault/  Przykładowy vault z projektem E36
docs/            Specyfikacja
```

## Uruchomienie (deweloperskie)

Wymagania:

- [Rust](https://rustup.rs) (stable)
- Node.js 20+
- macOS: Xcode Command Line Tools · Linux: [zależności Tauri](https://tauri.app/start/prerequisites/) · Windows: WebView2 + MSVC Build Tools

```bash
npm install
npm run tauri dev
```

W trybie deweloperskim aplikacja sama otwiera przykładowy vault z `examples/vault`.

Inne polecenia:

```bash
cargo test            # testy rdzenia
npm run check         # sprawdzenie typów w UI
npm run dev           # samo UI w przeglądarce (dane demo)
npm run tauri build   # instalator dla bieżącego systemu
```

## Licencja

[AGPL-3.0-or-later](LICENSE)
