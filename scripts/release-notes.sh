#!/bin/sh
# Opis wydania z CHANGELOG.md: scripts/release-notes.sh [--full] <wersja>
#
# Wypisuje sekcję `## <wersja>` (bez nagłówka). To trafia do latest.json, czyli
# do okna aktualizacji w aplikacji. Z --full dokleja stałą stopkę z
# .github/release-footer.md (pliki do pobrania, pierwsze uruchomienie): to jest
# pełny opis wydania na GitHubie. Kończy się błędem, gdy sekcji
# brakuje albo wersja w plikach aplikacji jest inna niż podana, bo updater
# porównuje właśnie wersję z tauri.conf.json.
set -eu
cd "$(dirname "$0")/.."
full=false
if [ "${1:-}" = "--full" ]; then full=true; shift; fi
version=${1:?podaj wersję, np. 0.1.1}
version=${version#v}

fail() { echo "BŁĄD: $*" >&2; exit 1; }

for pair in \
    "app/tauri.conf.json:$(sed -n 's/^  "version": "\(.*\)",$/\1/p' app/tauri.conf.json)" \
    "package.json:$(sed -n 's/^  "version": "\(.*\)",$/\1/p' package.json)" \
    "Cargo.toml:$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml)"; do
    file=${pair%%:*}
    found=${pair#*:}
    [ "$found" = "$version" ] || fail "$file ma wersję '$found', a wydanie to $version"
done

# Sekcja od `## <wersja>` (dalej może być data) do następnego `## `,
# bez pustych linii na początku i na końcu.
notes=$(awk -v v="$version" '
    /^## / { inside = ($2 == v); next }
    inside { lines[++n] = $0 }
    END {
        first = 1; while (first <= n && lines[first] ~ /^[[:space:]]*$/) first++
        last = n;  while (last >= first && lines[last] ~ /^[[:space:]]*$/) last--
        for (i = first; i <= last; i++) print lines[i]
    }' CHANGELOG.md)
[ -n "$notes" ] || fail "w CHANGELOG.md nie ma sekcji '## $version' albo jest pusta"
printf '%s\n' "$notes"
if $full; then
    printf '\n'
    cat .github/release-footer.md
fi
