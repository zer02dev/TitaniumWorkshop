#!/bin/sh
# Sprawdza gotowy obraz z prawdziwym compose.yml: deploy/test-image.sh <obraz>
#
# Tylko na Linuksie z lokalnym dyskiem. Na folderach z Maca w Docker Desktop
# blokady plików nie działają między poleceniami `docker exec`.
# Folder testu zostaje na dysku, więc najlepiej użyć środowiska tymczasowego.
set -eu
image=${1:?podaj obraz}
here=$(cd "$(dirname "$0")" && pwd)
[ "$(uname -s)" = Linux ] || { echo "Ten test działa tylko na Linuksie." >&2; exit 1; }
base=$(cd "$(mktemp -d)" && pwd -P)
echo "Folder testu: $base"
mkdir "$base/state" "$base/data" "$base/host" "$base/empty"

# Foldery należą do użytkownika serwera, jak po instalacji.
as_root() { docker run --rm --platform linux/amd64 --user 0:0 --network none -v "$base:/base" "$helper" "$@"; }
helper=busybox:1.37.0
as_root chown -R 10001:10001 /base/state /base/data /base/empty
as_root chmod 700 /base/state /base/data /base/empty

export TITANIUM_IMAGE="$image" TITANIUM_LISTEN=127.0.0.1
export TITANIUM_STATE_DIR="$base/state" TITANIUM_DATA_DIR="$base/data" TITANIUM_HOST_DIR="$base/host"
compose() { docker compose --env-file /dev/null -p titanium-image-test -f "$here/compose.yml" "$@"; }
cleanup() {
    result=$?
    [ "$result" = 0 ] || compose logs --no-color 2>&1 | tail -30
    compose down --timeout 5 >/dev/null 2>&1 || true
    exit "$result"
}
trap cleanup EXIT
fail() { echo "BŁĄD: $1" >&2; exit 1; }
server() { compose exec -T titanium-server titanium-server "$@"; }
inspect() { docker inspect -f "$1" "$(compose ps -aq titanium-server)"; }

echo "Start i stan"
compose up -d --wait --wait-timeout 90
[ "$(inspect '{{.Config.User}} {{.HostConfig.ReadonlyRootfs}} {{.HostConfig.CapDrop}} {{.HostConfig.Privileged}}')" = "10001:10001 true [ALL] false" ] ||
    fail "kontener ma za szerokie uprawnienia"
[ "$(inspect '{{len .Mounts}}')" = 3 ] || fail "inne montowania niż w compose.yml"

echo "Polecenia"
# Kodu nie wypisujemy, nawet testowego.
server pair-admin --address 127.0.0.1:8443 2>/dev/null | grep -q '^titanium://127.0.0.1:8443/#' || fail "pair-admin"
server export-db >/dev/null
server verify >/dev/null
if server restore --from /data/.server/db-export/server.db --replace 2>/dev/null; then fail "restore przy działającym serwerze"; fi

echo "Zatrzymanie i ponowny start"
compose stop
[ "$(inspect '{{.State.ExitCode}} {{.State.OOMKilled}}')" = "0 false" ] || fail "niepoprawne zatrzymanie"
compose logs --no-color | grep -q 'Zatrzymano' || fail "serwer nie dokończył zamykania"
compose up -d --wait --wait-timeout 90
compose down

echo "Brak dysku z danymi"
as_root mv /base/data /base/moved
if compose up -d --wait --wait-timeout 20 >/dev/null 2>&1; then fail "start bez folderu z danymi"; fi
[ ! -e "$base/data" ] || fail "Docker utworzył pusty folder"
compose down >/dev/null 2>&1
TITANIUM_DATA_DIR="$base/empty"
if compose up -d --wait --wait-timeout 20 >/dev/null 2>&1; then fail "start z pustym dyskiem"; fi
compose logs --no-color | grep -q 'server/instance' || fail "brak wyjaśnienia w logu"
compose down >/dev/null 2>&1
[ -z "$(as_root ls -A /base/empty)" ] || fail "serwer zapisał coś na pustym dysku"
as_root mv /base/moved /base/data
TITANIUM_DATA_DIR="$base/data"
compose up -d --wait --wait-timeout 90
server verify >/dev/null
echo "Obraz działa poprawnie."
