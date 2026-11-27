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

## Statusy

| Typ | Statusy |
|---|---|
| plan | `pomysl`, `research`, `decyzja`, `zaplanowane`, `odrzucone` |
| task | `do-zrobienia`, `w-trakcie`, `zrobione`, `wstrzymane` |
| part | `planowana`, `zamowiona`, `dostarczona`, `zamontowana`, `zwrot`, `do-sprzedazy` |
| assumption | `aktywne`, `zmienione`, `porzucone`; pole `kind`: `cel`, `ograniczenie`, `wymaganie`, `poza-zakresem`, `decyzja` |
