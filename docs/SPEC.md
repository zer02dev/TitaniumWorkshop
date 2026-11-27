# TitaniumWorkshop — specyfikacja

> Wersja robocza 0.1 · 2026-11-27
> Status: ustalenia przed rozpoczęciem kodu

## 1. Wizja

TitaniumWorkshop to aplikacja open-source do organizowania, planowania i dokumentowania projektów technicznych — na start **budowy i przebudowy samochodów**, docelowo dowolnych projektów (remonty, elektronika, warsztat).

Ma rozwiązać główny problem z Obsidianem/Notion: **ciągłe skakanie między notatkami**. Wszystko, co dotyczy danego fragmentu projektu (np. silnika), jest w jednym miejscu i jest ze sobą powiązane.

## 2. Zasady

1. **Wszystko jest obiektem** — zadanie, notatka, część, plan, wydatek, założenie to obiekty różnych typów z polami i powiązaniami.
2. **Otwarty format** — każdy obiekt to plik Markdown z frontmatterem YAML. Pliki są źródłem prawdy. Folder da się czytać bez aplikacji (Finder, Obsidian, edytor tekstu, AI).
3. **Local-first** — działa w pełni offline, dane są na urządzeniu użytkownika.
4. **Bez blokady** — żadnych zamkniętych formatów; eksport to po prostu folder.
5. **AI-friendly** — użytkownik może podpiąć własne AI do folderu (jak dziś vault Obsidiana).
6. **Lekko i szybko** — mały rozmiar aplikacji, szybki start, płynne listy nawet przy tysiącach obiektów.
7. **Gotowe na start, elastyczne później** — typy samochodowe działają od razu, bez konfiguracji; własne typy i pola przychodzą w późniejszych wersjach.

## 3. Stack

| Warstwa | Technologia |
|---|---|
| Rdzeń (dane, indeks, logika, sync) | **Rust** |
| Aplikacja desktopowa | **Tauri 2** (macOS, Windows, Linux) |
| Interfejs | **TypeScript + Svelte** (Vite) |
| Edytor tekstu | TipTap (ProseMirror) |
| Indeks / wyszukiwanie | SQLite (FTS5) — tylko cache, odbudowywalny z plików |
| Serwer sync (self-hosted) | Rust, ten sam `core`, obraz Docker |
| Licencja | **AGPL-3.0-or-later** |

Układ repozytorium:

```
TitaniumWorkshop/
├── crates/
│   ├── core/      ← model obiektów, parser Markdown/YAML, indeks, walidacja
│   ├── sync/      ← abstrakcja synchronizacji + providery
│   └── server/    ← titanium-server (self-hosted)
├── app/           ← Tauri 2: łączy core z UI
├── ui/            ← Svelte + TypeScript
├── docs/
├── LICENSE
└── README.md
```

`core` nie zależy od Tauri — może być później użyty w serwerze, CLI albo skompilowany do WASM.

## 4. Hierarchia

```
Projekt (np. E36)
├── Panel projektu          ← przegląd całości ze wszystkich regionów
├── Założenia projektowe    ← na poziomie całego projektu
└── Regiony
    ├── Silnik
    │   ├── Panel regionu   ← przegląd regionu
    │   ├── Założenia regionu
    │   └── Moduły: Planowanie, Zadania, Notatki, Części, ...
    ├── Napęd
    ├── Zawieszenie
    ├── Hamulce
    ├── Elektryka
    ├── Nadwozie
    ├── Wnętrze
    └── Ogólne              ← rzeczy dotyczące całego auta
```

- Lista regionów jest domyślna i konfigurowalna (dodawanie, usuwanie, zmiana nazwy, kolejność).
- Obiekt ma **jeden region główny** (określa folder) i opcjonalnie **dodatkowe regiony** (pole `regions`).
- **Panel projektu** agreguje dane ze wszystkich regionów: budżet, zadania w toku, części w drodze, ostatnie wpisy, aktywne założenia.

## 5. Założenia projektowe

Kluczowy element — zapisuje **po co i w jakich granicach** budujemy. Wracamy do nich przy każdej decyzji.

Założenia istnieją na dwóch poziomach: **projektu** (całe auto) i **regionu** (np. silnik).

### Rodzaje założeń

| Rodzaj | Przykład |
|---|---|
| **Cel** | „300 KM na kołach”, „auto na tor i na co dzień” |
| **Ograniczenie** | „budżet całkowity 40 000 zł”, „musi przejść przegląd”, „masa max 1250 kg” |
| **Wymaganie** | „silnik z rodziny M50/M52”, „zachowany oryginalny wygląd wnętrza” |
| **Poza zakresem** | „nie robimy klimatyzacji”, „bez zmian w nadwoziu” |
| **Decyzja** | „wybieramy turbo zamiast kompresora” — z uzasadnieniem |

### Zasady działania

- Każde założenie ma status: `aktywne` / `zmienione` / `porzucone`.
- Zmiana założenia nie kasuje starego — nowe wskazuje na poprzednie (`supersedes`), więc zostaje **historia**, dlaczego zmieniliśmy kierunek.
- **Decyzja** ma strukturę: kontekst → rozważane opcje → wybór → uzasadnienie → data.
- Plany i zadania mogą linkować do założeń, które realizują.
- Aktywne założenia są zawsze widoczne na górze panelu projektu i panelu regionu.
- Później (v0.4+): ostrzeżenia, gdy coś łamie założenie, np. suma wydatków przekracza ograniczenie budżetowe.

## 6. Moduły

Kolejność według ważności:

| # | Moduł | Opis |
|---|---|---|
| 1 | **Zadania** | Kanban i lista; statusy, checklisty, terminy, zależności, powiązane części, notatki i zdjęcia |
| 2 | **Notatki** | Bogaty edytor (nagłówki, tabele, callouty, checklisty, obrazy), linki `[[...]]`, osadzanie obiektów, backlinki |
| 3 | **Planowanie** | Etap przed zadaniem: pomysły, research, porównanie wariantów, decyzje |
| 4 | **Części** | Lista części (BOM): numer katalogowy, producent, sklep, cena, status, zdjęcia |
| 5 | **Dziennik** | Chronologiczny build log: tekst + zdjęcia, linki `@` do obiektów |
| 6 | **Specyfikacje** | Momenty dokręcania, płyny, wymiary, kody — duże, czytelne karty |
| 7 | **Budżet** | Wydatki z kategoriami i paragonami, plan vs rzeczywistość |
| 8 | **Pliki i media** | Galeria zdjęć, PDF-y (instrukcje, schematy), adnotacje na zdjęciach |
| 9 | **Canvas** | Wolna tablica z prawdziwymi obiektami: moodboard, schematy |
| 10 | **Kontakty** | Sklepy, warsztaty, fachowcy |

### 6.1 Planowanie — przepływ

```
💡 Pomysł → 🔍 Research → ⚖️ Decyzja → 📋 Zaplanowane → ✅ Zadania
```

Plan zawiera: opis i cel, **warianty do porównania** (tabela: cena, plusy, minusy, linki), research (linki, notatki, pliki), szacowany koszt i czas, zależności, listę potrzebnych części (jako „planowane”), linki do założeń.

Gotowy plan → jednym kliknięciem **tworzy zadania**. Plan zostaje i jest z nimi powiązany. Gdy wybór wariantu jest ważny — plan może utworzyć **Decyzję** w założeniach.

### 6.2 Statusy

| Typ | Statusy |
|---|---|
| Plan | `pomysl` → `research` → `decyzja` → `zaplanowane` (+ `odrzucone`) |
| Zadanie | `do-zrobienia` → `w-trakcie` → `zrobione` (+ `wstrzymane`) |
| Część | `planowana` → `zamowiona` → `dostarczona` → `zamontowana` (+ `zwrot`, `do-sprzedazy`) |
| Założenie | `aktywne` / `zmienione` / `porzucone` |

## 7. Format plików

### 7.1 Struktura folderu (vault)

```
TitaniumWorkshop/                 ← folder wybrany przez użytkownika (np. w iCloud Drive)
├── .titanium/
│   └── vault.toml                ← id vaulta, wersja schematu, lista regionów domyślnych
├── AGENTS.md                     ← opis formatu dla AI
├── inbox/                        ← szybkie zapiski (później z telefonu)
└── projects/
    └── e36/
        ├── project.md
        ├── assumptions/          ← założenia całego projektu
        └── regions/
            ├── silnik/
            │   ├── region.md
            │   ├── assumptions/
            │   ├── plans/
            │   ├── tasks/
            │   ├── notes/
            │   ├── parts/
            │   ├── log/
            │   ├── specs/
            │   ├── expenses/
            │   └── files/        ← zdjęcia, PDF-y
            └── ...
```

**Ważne:** indeks SQLite i inne dane lokalne **nie** leżą w vaulcie (SQLite w iCloud może się uszkodzić i niepotrzebnie się synchronizuje). Trzymamy je w katalogu danych aplikacji, np. `~/Library/Application Support/TitaniumWorkshop/vaults/<vault-id>/`.

### 7.2 Obiekt

```markdown
---
id: 01JD8X2K9MQ4V7T3N5B6C8D0EF
type: task
title: Montaż turbo
status: w-trakcie
project: e36
region: silnik
regions: [elektryka]
parts: ["[[turbo-gt2860]]", "[[kolektor-wydechowy]]"]
plan: "[[turbo-vs-kompresor]]"
due: 2026-12-15
created: 2026-11-27T18:20:00Z
updated: 2026-11-27T18:20:00Z
---

## Plan
- [x] Zdjąć stary kolektor
- [ ] Zamontować turbo

Sprawdzić luz na wałku przed montażem.
```

- `id` — **ULID**, stały; zmiana nazwy pliku czy przeniesienie nie psuje powiązań.
- Nazwa pliku = czytelny „slug” z tytułu (`montaz-turbo.md`).
- Linki `[[slug]]` — kompatybilne z Obsidianem; aplikacja rozwiązuje je przez indeks, a przy zmianie nazwy aktualizuje.
- Pola nieznane aplikacji są **zachowywane** (nie kasujemy danych dopisanych ręcznie lub przez AI).
- Markdown: GFM (tabele, checklisty) + callouty `> [!note]`. Czego Markdown nie wyrazi (np. scalone komórki) → HTML wewnątrz pliku.

### 7.3 Założenie — przykład

```markdown
---
id: 01JD9A...
type: assumption
kind: decyzja
title: Turbo zamiast kompresora
status: aktywne
project: e36
region: silnik
supersedes: null
decided: 2026-11-20
---

## Kontekst
Cel 300 KM przy budżecie silnika 15 000 zł.

## Opcje
| Opcja | Koszt | Plusy | Minusy |
|---|---|---|---|
| Turbo GT2860 | 9 000 zł | moc, potencjał | lag, więcej roboty |
| Kompresor | 13 000 zł | liniowa moc | drogi, mniejszy potencjał |

## Wybór i uzasadnienie
Turbo — mieści się w budżecie i daje zapas na przyszłość.
```

## 8. Synchronizacja

Fundamenty od **v0.1**, żeby obie opcje działały bez przebudowy aplikacji.

### 8.1 Dwa tryby (do wyboru per vault)

| Tryb | Jak działa | Dla kogo |
|---|---|---|
| **Folder** | Vault leży w iCloud Drive / Dropbox / Google Drive / Syncthing. Aplikacja tylko obserwuje zmiany w plikach. | Na start, bez serwera |
| **Serwer** | Aplikacja synchronizuje się z `titanium-server` (self-hosted, Docker, np. serwer domowy). | Gdy użytkownik ma własny serwer; później podstawa dla telefonów i współpracy |

### 8.2 Fundamenty w rdzeniu

- **Abstrakcja `SyncProvider`** (trait w Ruście) — `FolderProvider` i `ServerProvider` implementują ten sam interfejs.
- **Obserwacja plików** (file watcher) — zmiany z zewnątrz (iCloud, edytor, AI) są wykrywane i indeksowane na bieżąco.
- **Stan każdego pliku**: `id`, ścieżka, hash treści, numer rewizji, ostatnie urządzenie — w lokalnym indeksie.
- **ID urządzenia** — każde urządzenie ma swój identyfikator (do wykrywania konfliktów i historii).
- **Dziennik zmian** (change journal) — lokalna lista zmian od ostatniej synchronizacji; serwer i klient wymieniają się zmianami „od kursora”.
- **Załączniki adresowane hashem** — zdjęcia/PDF-y identyfikowane po hashu treści, przesyłane raz.
- **Ścieżki względne** — żadnych ścieżek bezwzględnych w danych.

### 8.3 Konflikty

- Jeden użytkownik + mały plik na obiekt → konflikty rzadkie.
- **Frontmatter**: scalanie pole po polu (różne pola zmienione na dwóch urządzeniach → oba zachowane).
- **Treść**: scalanie trójstronne; gdy się nie da → zachowujemy obie wersje i pokazujemy porównanie do ręcznego wyboru.
- Tryb Folder: wykrywanie plików konfliktowych tworzonych przez iCloud/Dropbox (np. `plik 2.md`) i proponowanie scalenia.

### 8.4 iCloud — uwagi

- iCloud może „wyrzucić” rzadko używane pliki z dysku (opcja „Optymalizuj miejsce na Macu”). Aplikacja musi umieć je dociągnąć albo poinformować użytkownika.
- Do indeksu nie używamy plików w iCloud (patrz 7.1).

### 8.5 titanium-server (później)

- Ten sam `core` w Ruście, pojedynczy plik binarny lub obraz Docker.
- Trzyma kopię vaulta jako zwykłe pliki `.md` (backup da się czytać bez aplikacji).
- Uwierzytelnianie tokenami urządzeń.
- Opcjonalnie później: szyfrowanie end-to-end.
- Ten sam serwer obsłuży w przyszłości PWA/aplikację na telefon i współpracę.

## 9. AI

- **`AGENTS.md`** w głównym folderze vaulta — opis typów, pól, statusów, struktury folderów i konwencji. Generowany przez aplikację i aktualizowany przy zmianie schematu.
- AI pracujące na plikach musi zachować `id` i poprawny frontmatter; aplikacja waliduje pliki po zmianach z zewnątrz i zgłasza błędy (zamiast je cicho psuć).
- **Później (v0.4):** wbudowany serwer **MCP** — narzędzia typu „znajdź zadania bez części”, „dodaj wydatek”, „podsumuj budżet regionu”.

## 10. UI — desktop

```
┌────────────────┬─────────────────────────────────────────┬──────────────┐
│ 🔍 ⌘K          │ E36 › Silnik                            │ Szczegóły    │
│                │ [Panel][Planowanie][Zadania][Notatki]…  │              │
│ PROJEKTY       │                                         │ (wybrany     │
│ ▾ E36          │ 📌 Założenia: 300 KM · budżet 15 000 zł │  obiekt)     │
│   Panel        │                                         │              │
│   Założenia    │ 💡 Planowanie        │ ✅ Zadania w toku│ Powiązane:   │
│   ▸ Silnik     │  ⚖️ Turbo vs kompr.  │  • Demontaż      │ • ...        │
│   ▸ Napęd      │  🔍 Mapa ECU         │  • Uszczelka     │              │
│   ▸ Zawieszenie│                      │                  │ Wspomniane w:│
│   ▸ ...        │ 📝 Ostatnie notatki  │ 🔩 4 w drodze    │ • ...        │
│ ▸ Miata        │                      │ 💰 6 200/12 000  │              │
└────────────────┴─────────────────────────────────────────┴──────────────┘
```

- **Lewy pasek**: projekty → panel, założenia, regiony.
- **Środek**: panel regionu lub widok modułu; przełącznik widoków (tabela / kanban / lista / galeria).
- **Prawy panel** (chowany): szczegóły obiektu, powiązania, backlinki.
- **Przeciw skakaniu między notatkami**: panel powiązań, podgląd po najechaniu na link, karty i podział ekranu, szybki przełącznik `⌘K` / `Ctrl+K`.
- Jasny i ciemny motyw.

## 11. Kolejność prac

Najpierw **desktop**, telefony później.

| Wersja | Zakres |
|---|---|
| **v0.1** | Format plików + parser, indeks SQLite, file watcher, `SyncProvider` (tryb Folder), Projekt → Region → Panel, **Założenia**, **Zadania**, **Notatki**, panel powiązań, `⌘K` |
| **v0.2** | **Planowanie** (warianty, decyzje, plan → zadania), **Części**, **Dziennik**, **Specyfikacje**, `AGENTS.md` |
| **v0.3** | **Budżet**, **Pliki i media**, rozwiązywanie konfliktów w UI, eksport (HTML build log, CSV) |
| **v0.4** | **titanium-server** + tryb Serwer, serwer MCP, ostrzeżenia z założeń |
| **v0.5** | Telefon (PWA albo Tauri mobile — decyzja później), szybkie zapiski i zdjęcia |
| **v0.6+** | Canvas, Kontakty, własne typy i pola, szablony dla innych dziedzin, współpraca |

## 12. Otwarte kwestie

- Telefon: PWA (z serwerem) czy natywna aplikacja Tauri (konto Apple Developer) — decyzja przy v0.5.
- Czy edytor notatek ma działać jako WYSIWYG zawsze, czy z przełącznikiem na surowy Markdown.
- Szablony projektów (np. „Restomod”, „Swap silnika”, „Track car”) — jakie regiony, założenia i plany startowe.
- Szyfrowanie end-to-end w trybie Serwer.
