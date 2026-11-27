# Vault TitaniumWorkshop: instrukcja dla AI

Ten folder to dane aplikacji TitaniumWorkshop. Każdy obiekt to plik Markdown z frontmatterem YAML.

## Struktura

- `projects/<projekt>/project.md`: projekt
- `projects/<projekt>/assumptions/`: założenia całego projektu
- `projects/<projekt>/regions/<region>/region.md`: region (np. silnik)
- `projects/<projekt>/regions/<region>/<folder>/`: obiekty regionu:
  `assumptions`, `plans`, `tasks`, `notes`, `parts`, `specs`, `log`, `expenses`
- `inbox/`: szybkie, nieprzypisane zapiski

## Zasady

- Każdy obiekt ma pola `id` (ULID, **nigdy nie zmieniaj**), `type` i `title`.
- `type`: `project`, `region`, `assumption`, `plan`, `task`, `note`, `part`, `spec`, `log`, `expense`, `contact`.
- Nie usuwaj pól, których nie rozumiesz.
- Linki do innych obiektów: `[[nazwa-pliku-bez-md]]`.
- Nie edytuj folderu `.titanium/`.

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
```

Kwota części = `price × quantity`. Części ze statusem `zwrot` i `do-sprzedazy` nie wliczają się do kosztów budowy.

## Statusy

| Typ | Statusy |
|---|---|
| plan | `pomysl`, `research`, `decyzja`, `zaplanowane`, `odrzucone` |
| task | `do-zrobienia`, `w-trakcie`, `zrobione`, `wstrzymane` |
| part | `planowana`, `zamowiona`, `dostarczona`, `zamontowana`, `zwrot`, `do-sprzedazy` |
| assumption | `aktywne`, `zmienione`, `porzucone`; pole `kind`: `cel`, `ograniczenie`, `wymaganie`, `poza-zakresem`, `decyzja` |
