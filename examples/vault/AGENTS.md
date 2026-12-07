# Vault TitaniumWorkshop: instrukcja dla AI

Ten folder to dane aplikacji TitaniumWorkshop. Każdy obiekt to plik Markdown z frontmatterem YAML.

## Struktura

- `projects/<projekt>/project.md`: projekt
- `projects/<projekt>/assumptions/`: założenia całego projektu
- `projects/<projekt>/regions/<region>/region.md`: region (np. silnik)
- `projects/<projekt>/regions/<region>/<folder>/`: obiekty regionu:
  `assumptions`, `plans`, `tasks`, `notes`, `parts`, `specs`, `log`, `expenses`, `storage`, `file-notes`
- `inbox/`: szybkie, nieprzypisane zapiski

## Zasady

- Każdy obiekt ma pola `id` (ULID, **nigdy nie zmieniaj**), `type` i `title`.
- `type`: `project`, `region`, `assumption`, `plan`, `task`, `note`, `part`, `spec`, `log`, `expense`, `storage`, `contact`, `file`.
- Projekt może mieć pole `icon` (bez niego ma ikonę domyślną). Dozwolone nazwy:
  `car`, `truck`, `bike`, `boat`, `plane`, `compass`, `mountain`, `tent`, `home`, `hammer`,
  `wrench`, `ruler`, `zap`, `chip`, `monitor`, `camera`, `music`, `book`, `briefcase`, `calendar`,
  `leaf`, `star`, `heart`.
- Nazwę projektu lub regionu zmieniaj tylko w polu `title`. Nie zmieniaj nazwy folderu.
- Nie usuwaj pól, których nie rozumiesz.
- Linki do innych obiektów: `[[nazwa-pliku-bez-md]]`.
- Linki do plików i folderów z modułu Pliki: pełna ścieżka, a po niej tytuł. Ścieżka folderu kończy się `/`:
  `[[projects/e36/regions/silnik/documents/Faktury/|Faktury]]`.
- Wzory LaTeX: `$...$` w tekście, `$$...$$` w osobnych wierszach. Nie używaj `\(...\)` ani `\[...\]`.
  Zwykły znak dolara, który mógłby zacząć wzór, zapisz jako `\$`.
- Pomijaj folder `.titanium/`: nie czytaj go i nie edytuj. W `.titanium/trash/` są usunięte rzeczy.
- Link bez pliku prowadzi do usuniętego obiektu. Krok planu z takim linkiem w `task` traktuj jak usunięty.

## Plany (`plans/`)

Pola planu (wszystkie opcjonalne):

```yaml
cost_estimate: 15000          # szacowany koszt w zł
time_estimate: miesiąc        # szacowany czas, tekst
variants:                     # warianty do porównania
  - name: Turbo GT2860RS
    cost: 9000
    pros: moc, potencjał
    cons: lag
    link: https://...
chosen: Turbo GT2860RS        # nazwa wybranego wariantu
steps:                        # kroki; `task` = link do utworzonego zadania
  - title: Montaż turbo
    task: '[[montaz-turbo]]'
  - title: Strojenie na hamowni
decision: '[[turbo-zamiast-kompresora]]'   # założenie typu decyzja
```

Zadania utworzone z planu mają pole `plan: '[[slug-planu]]'`.

## Części (`parts/`)

Pola części (wszystkie opcjonalne):

```yaml
manufacturer: Garrett         # producent
part_number: 836026-5001S     # numer katalogowy
shop: Turbo-Tec               # sklep / dostawca
link: https://...             # strona produktu
price: 9000                   # cena za sztukę w zł
quantity: 1                   # ilość (domyślnie 1)
ordered: 2026-11-20           # data zamówienia
location: '[[pudlo-tloki]]'   # gdzie leży: link do miejsca w magazynie
```

Kwota części = `price × quantity`. Części ze statusem `zwrot`, `do-sprzedazy` i `zdemontowana` nie wliczają się
do kosztów budowy. `zdemontowana` to część zdjęta z auta i odłożona (np. przy rozbiórce silnika).

## Magazyn (`storage/`)

Miejsce, w którym leżą rzeczy: regał, półka, pudło. Treść opisuje zawartość; zdjęcia wstawia się jak w notatkach.

```yaml
code: K7M                     # kod napisany markerem na pudełku
kind: pudlo                   # regal | polka | pudlo | szuflada | inne
in: '[[regal-w-garazu]]'      # miejsce, w którym to stoi (opcjonalnie)
photo: '[[projects/e36/regions/silnik/files/pudlo-k7m.jpg]]'   # zdjęcie główne (opcjonalnie)
```

- `code` ma 3–4 znaki z alfabetu `ACDEFHJKLMNPRTUWXY3479` (bez znaków łatwych do pomylenia: O/0, I/1, S/5, B/8,
  Z/2, G/6, Q, V), zapisane wielkimi literami. Kod jest **unikalny w całym vaulcie**. Nie zmieniaj kodu
  istniejącego miejsca: jest napisany na pudełku.
- Przez MCP `create_object` bez `code` losuje wolny kod, a `find_code` szuka miejsca po kodzie (toleruje
  pomyłki odczytu, np. `0` zamiast `D`).
- `photo` to zdjęcie główne miejsca (np. pudła z kodem), pokazywane na liście i w szczegółach. Plik leży w `files/`
  regionu miejsca. Kolejne zdjęcia zawartości wstawia się do treści.
- `in` może wskazywać miejsce z innego regionu tego samego projektu (np. wspólny regał w regionie „Ogólne”).
- Co leży w miejscu: części z polem `location` na to miejsce, miejsca z `in` na nie i obiekty, które
  linkują do niego `[[...]]`.

## Specyfikacje (`specs/`)

Karta z wartościami do szybkiego podglądu:

```yaml
category: moment     # moment | plyny | wymiary | elektryka | kody | inne
source: TIS BMW      # skąd dane (opcjonalnie)
items:
  - name: Śruby kolektora
    value: '25'
    unit: Nm
    note: z pastą miedzianą   # opcjonalnie
```

Prostszy zapis z jedną wartością też jest poprawny: `value: 6,5 l 5W-40`.

## Wydatki (`expenses/`)

Wydatki inne niż części (usługi, narzędzia, chemia, transport, opłaty):

```yaml
amount: 350          # kwota w zł
date: 2026-11-05
category: uslugi     # uslugi | narzedzia | chemia | eksploatacja | transport | oplaty | inne
vendor: Dyno Garage  # komu zapłacono (opcjonalnie)
```

Zdjęcie paragonu wstawia się do treści jak każde zdjęcie (`![[...]]`).

## Limity budżetu

Limit to założenie typu `ograniczenie` z polem `budget` (zł), np. `budget: 15000`:
w `projects/<projekt>/assumptions/` dla całego projektu albo w `assumptions/` regionu.
Koszty liczone do limitu = wydatki + części ze statusem `zamowiona`, `dostarczona`, `zamontowana`.

## Dziennik (`log/`)

Wpis dziennika to jeden dzień pracy:

```yaml
date: 2026-11-24      # dzień pracy
hours: 4              # czas pracy w godzinach (opcjonalnie)
```

Nazwa pliku zaczyna się od daty, np. `2026-11-24-przymiarka-turbo.md`.

## Tablice (`canvases/`)

Tablice to pliki `.canvas` w otwartym formacie [JSON Canvas](https://jsoncanvas.org), tym samym co w Obsidianie.
Nazwa pliku jest tytułem tablicy. Węzły typu `file` wskazują ścieżkę względem vaulta
(obiekt `.md` albo plik z `files/` lub `documents/`). Kolory `"1"`–`"6"` to kolory z palety JSON Canvas.

## Założenia: zmiana

Zmienione założenie nie jest nadpisywane: nowe dostaje pole `supersedes: '[[stare]]'`,
a stare status `zmienione`.

## Załączniki (`files/`) i moduł Pliki (`documents/`)

- `regions/<region>/files/`: załączniki notatek, dziennika, wydatków i tablic.
- `regions/<region>/documents/`: moduł Pliki. Mogą w nim być podfoldery.

W treści osadza się je składnią Obsidiana ze ścieżką względem vaulta:

```markdown
![[projects/e36/regions/silnik/files/turbo-przymiarka.jpg]]
```

Pliki `.md` w tych folderach to zwykłe dokumenty, a nie obiekty. Nie przenoś tych plików i nie zmieniaj nazw
plików ani folderów: wskazują na nie treści, tablice i opisy. W module Pliki robi to aplikacja, która
aktualizuje opisy.

Tytuł, znaczniki i zakładki pliku są w osobnym obiekcie typu `file` w `file-notes/` (samego zdjęcia ani PDF-a
nie zmieniamy). Tworzy go aplikacja, gdy jest co zapisać:

```yaml
file: projects/e36/regions/silnik/documents/Instrukcje/instrukcja.pdf   # nie zmieniaj
marks:                 # znaczniki X na zdjęciach i PDF-ach
  - id: a1b2c3         # unikalne na liście
    page: 12           # tylko w PDF-ach, od 1
    x: 0.42            # od 0 (lewa krawędź) do 1 (prawa)
    y: 0.17            # od 0 (góra) do 1 (dół)
    color: '1'         # '1'–'6', jak na tablicach
    label: Śruba M8
bookmarks:             # zakładki, tylko w PDF-ach
  - id: d4e5f6
    page: 30
    title: Momenty dokręcania
```

## Nazwy plików

Nazwa pliku (bez `.md`) musi być **unikalna w całym projekcie**: to na nią wskazują linki `[[...]]`.
Powstaje z tytułu: `Montaż turbo` to `montaz-turbo.md`, a przy powtórzeniu `montaz-turbo-2.md`.
Po zmianie tytułu w aplikacji albo przez MCP nazwa pliku i linki zmieniają się same. Jeśli zmieniasz tytuł
bezpośrednio w pliku, nie zmieniaj jego nazwy: można to potem poprawić w ustawieniach aplikacji.

## Statusy

| Typ | Statusy |
|---|---|
| plan | `pomysl`, `research`, `decyzja`, `zaplanowane`, `odrzucone` |
| task | kolumny tablicy zadań, domyślnie `do-zrobienia`, `w-trakcie`, `wstrzymane`, `zrobione` (zob. niżej) |
| part | `planowana`, `zamowiona`, `dostarczona`, `zamontowana`, `zdemontowana`, `zwrot`, `do-sprzedazy` |
| assumption | `aktywne`, `zmienione`, `porzucone`; pole `kind`: `cel`, `ograniczenie`, `wymaganie`, `poza-zakresem`, `decyzja` |

### Kolumny zadań

Status zadania to klucz kolumny tablicy Kanban. Użytkownik może dodawać własne kolumny (np. `anulowane`),
zmieniać ich nazwy i kolejność oraz oznaczać kilka z nich jako ukończone. Lista jest w `.titanium/vault.toml`
w polu `task_statuses`. Wolno ją czytać, ale nie zmieniaj jej:

```toml
[[task_statuses]]
key = "do-zrobienia"   # wartość pola `status` w pliku zadania; stała, nie zmienia się z nazwą
[[task_statuses]]
key = "anulowane"
name = "Anulowane"     # nazwa kolumny; brak = nazwa domyślna wbudowanej kolumny
done = true            # zadania w tej kolumnie są ukończone
```

Bez pola `task_statuses` obowiązują wbudowane kolumny z tabeli wyżej, a ukończona jest tylko `zrobione`.
Przez MCP `vault_guide` podaje kolumny tego vaulta, a `list_objects` dodaje przy zadaniach pole `done`.
Zadanie ze statusem spoza listy aplikacja pokazuje w pierwszej kolumnie. Nowe zadanie dostaje status pierwszej kolumny.
