#!/bin/sh
# Pełne sprawdzenie serwera. Gdy wszystko przejdzie, zapisuje dokładnie ten
# sprawdzony obraz w target/image/. Niczego nie publikuje.
#
# Działa na Macu i Linuksie. Wymaga cargo, gita i Dockera. Testy Btrfs
# i obrazu używają tymczasowych kontenerów z pełnymi uprawnieniami
# (--privileged), więc nie uruchamiaj ich na serwerze z ważnymi danymi.
#
#   deploy/check.sh         wszystkie testy oprócz emulatora
#   deploy/check.sh --cpu   także testy serwera na emulowanym Core 2 Duo (długie)
set -eu
cd "$(dirname "$0")/.."

cpu=false
for arg in "$@"; do
    case $arg in
        --cpu) cpu=true ;;
        *) echo "Nieznana opcja: $arg (dostępna: --cpu)" >&2; exit 2 ;;
    esac
done

commit=$(git rev-parse --short=12 HEAD)
# Obraz z niezapisanymi zmianami ma to w nazwie.
changes=$(git status --porcelain)
[ -z "$changes" ] || commit="$commit-dev"
image="titanium-server:$commit"
tools=titanium-server-tools
linux="titanium-check-linux-$$"
docker="titanium-check-docker-$$"
out=target/image
# Właściwą nazwę plik dostaje dopiero po wszystkich testach.
untested="$out/untested.tar"
file="$out/titanium-server-$commit.tar.gz"

# Kontenery są uruchomione z --rm, więc po zatrzymaniu znikają.
cleanup() { docker stop -t 2 "$linux" "$docker" >/dev/null 2>&1 || true; }
trap cleanup EXIT
trap 'exit 1' INT TERM
step() { printf '\n== %s\n' "$1"; }

step "Testy Rusta"
cargo test --locked --workspace

step "Skrypty"
docker build -q -t "$tools" - < deploy/Dockerfile.tools
docker run -d --rm --privileged --name "$linux" \
    -v "$PWD:/src:ro" -v titanium-check-target:/target -v titanium-check-cargo:/usr/local/cargo/registry \
    -e CARGO_TARGET_DIR=/target -e PYTHONDONTWRITEBYTECODE=1 -w /src "$tools" sleep infinity >/dev/null
docker exec "$linux" sh -euc 'shellcheck deploy/*.sh; python3 deploy/test_host_status.py'

step "Budowanie obrazu"
docker build --provenance=false --platform linux/amd64 -f deploy/Dockerfile -t "$image" .
mkdir -p "$out"
docker save -o "$untested" "$image"

step "Obraz i compose.yml (plik wczytany do osobnego Dockera)"
docker run -d --rm --privileged --name "$docker" -e DOCKER_TLS_CERTDIR= -v "$PWD/deploy:/deploy:ro" docker:28-dind >/dev/null
tries=0
until docker exec "$docker" docker info >/dev/null 2>&1; do
    tries=$((tries + 1))
    [ "$tries" -lt 60 ] || { echo "BŁĄD: osobny Docker nie wystartował" >&2; exit 1; }
    sleep 1
done
docker exec -i "$docker" docker load < "$untested"
docker exec -e TMPDIR=/home "$docker" /deploy/test-image.sh "$image"
docker stop -t 2 "$docker" >/dev/null

step "Serwer na Btrfs"
docker exec "$linux" sh -euc '
    truncate -s 8G /var/btrfs.img
    mkfs.btrfs -q /var/btrfs.img
    mkdir /mnt/btrfs
    mount -o loop /var/btrfs.img /mnt/btrfs
    TMPDIR=/mnt/btrfs cargo test --locked -p titanium-server --test e2e -- --include-ignored
    umount /mnt/btrfs'

if [ "$cpu" = true ]; then
    step "Program z obrazu w emulatorze Core 2 Duo"
    docker exec "$linux" mkdir /rootfs
    container=$(docker create --platform linux/amd64 "$image")
    docker export "$container" | docker exec -i "$linux" tar -x -C /rootfs
    docker rm "$container" >/dev/null
    docker exec "$linux" deploy/test-cpu.sh /rootfs
fi

step "Gotowe: wszystkie testy przeszły"
gzip -f "$untested"
mv "$untested.gz" "$file"
echo "Obraz:   $image"
[ "$cpu" = true ] || echo "Uwaga:   bez testu na Core 2 Duo (deploy/check.sh --cpu)"
echo "Plik:    $file"
if command -v sha256sum >/dev/null; then sha256sum "$file"; else shasum -a 256 "$file"; fi | awk '{print "SHA-256: " $1}'
