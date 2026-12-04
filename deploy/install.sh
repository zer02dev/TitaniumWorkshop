#!/bin/sh
# Installs or updates the TitaniumWorkshop sync server with Docker Compose.
#
#   sudo sh install.sh           first installation (asks for the address and folders)
#   sudo sh install.sh update    newer image, with a database export first
#
# Obraz pochodzi z GHCR i jest zapisany w .env po digeście, a compose.yml ma
# `pull_policy: never`, więc nic nie zmienia się bez tego skryptu.
#
# Optional settings (environment variables, so the script can run without
# questions):
#   TITANIUM_SOURCE   image to download (default ghcr.io/zer02dev/titanium-server:latest)
#   TITANIUM_STACK    folder for compose.yml and .env (default /opt/stacks/titanium-server)
#   TITANIUM_LISTEN   address the server listens on (an IPv4 address of this computer)
#   TITANIUM_APPDATA  database and key, best on an SSD (default /opt/appdata/titanium-server)
#   TITANIUM_DATA     vault files (default /srv/titanium-server/data)
#   TITANIUM_PAIR     yes or no: print a pairing code for the first administrator
set -eu

source_image=${TITANIUM_SOURCE:-ghcr.io/zer02dev/titanium-server:latest}
stack=${TITANIUM_STACK:-/opt/stacks/titanium-server}
compose_url=https://raw.githubusercontent.com/zer02dev/TitaniumWorkshop/main/deploy/compose.yml
script_dir=$(cd "$(dirname "$0")" && pwd)
port=8443

say() { printf '\n== %s\n' "$*"; }
fail() { printf '\nERROR: %s\n' "$*" >&2; exit 1; }

# Pytanie z wartością domyślną. Zmienna środowiskowa pomija pytanie.
# ask <zmienna> <pytanie> <domyślnie>; wynik w $answer.
ask() {
    eval "answer=\${$1:-}"
    [ -z "$answer" ] || return 0
    # Podpowłoka: błąd przekierowania nie może zakończyć skryptu.
    if (: < /dev/tty) 2> /dev/null; then
        printf '%s [%s]: ' "$2" "$3" > /dev/tty
        read -r answer < /dev/tty || answer=
    fi
    [ -n "$answer" ] || answer=$3
    [ -n "$answer" ] || fail "no answer for: $2 (or set $1)"
}

# Tylko proste ścieżki, żeby .env nie wymagał cudzysłowów.
check_path() {
    case $1 in
        /*) ;;
        *) fail "$1: use an absolute path" ;;
    esac
    case $1 in
        *[!A-Za-z0-9._/-]*) fail "$1: use only letters, digits, '.', '_', '-' and '/'" ;;
    esac
}

# Najbliższy istniejący folder (dla df i typu systemu plików).
existing() {
    dir=$1
    while [ ! -e "$dir" ]; do dir=$(dirname "$dir"); done
    printf '%s\n' "$dir"
}

check_disk() { # check_disk <folder> <min MB> <opis>
    dir=$(existing "$1")
    fs=$(stat -f -c %T "$dir")
    case $fs in
        nfs* | cifs | smb* | fuse* | 9p | v9fs | overlayfs | overlay)
            fail "$1 is on $fs. Use a local Linux file system: file locks may not work here, which can damage the database." ;;
    esac
    free=$(df -Pk "$dir" | awk 'NR == 2 { print int($4 / 1024) }')
    [ "$free" -ge "$2" ] || fail "$1 has $free MB free, the server needs at least $2 MB for $3"
    printf '%s: %s, %s MB free\n' "$1" "$fs" "$free"
}

check_host() {
    [ "$(id -u)" = 0 ] || fail "run as root: sudo sh $0 ${1:-}"
    [ "$(uname -s)" = Linux ] || fail "the server runs on Linux only"
    case $(uname -m) in
        x86_64 | amd64) ;;
        *) fail "the image is built for x86-64 only, this computer is $(uname -m)" ;;
    esac
    command -v docker > /dev/null || fail "Docker is not installed, see https://docs.docker.com/engine/install/"
    docker compose version > /dev/null 2>&1 || fail "Docker Compose v2 is missing (package docker-compose-plugin)"
    docker info > /dev/null 2>&1 || fail "Docker is not running"
}

# Pobiera obraz i zapisuje w $pinned jego nazwę z digestem.
pull() {
    say "Downloading $source_image"
    docker pull --platform linux/amd64 "$source_image" > /dev/null || fail "could not download $source_image"
    case $source_image in
        *@sha256:*) pinned=$source_image ;;
        *)
            repo=${source_image%:*}
            pinned=$(docker image inspect -f '{{range .RepoDigests}}{{println .}}{{end}}' "$source_image" |
                grep -m1 "^$repo@sha256:") || fail "no digest for $source_image"
            ;;
    esac
    echo "$pinned"
}

compose() { (cd "$stack" && docker compose "$@"); }

start() {
    say "Starting the server"
    if ! compose up -d --wait --wait-timeout 120; then
        compose logs --no-color --tail 30 >&2 || true
        return 1
    fi
    compose ps
}

install_server() {
    check_host
    [ ! -e "$stack/.env" ] || fail "already installed in $stack. To update: sudo sh $0 update"

    say "Address"
    echo "The server listens on one address of this computer, e.g. its LAN or Tailscale address."
    echo "Do not forward port $port on your router: use a VPN to reach it from outside."
    ip -4 -o addr show scope global | awk '{ split($4, a, "/"); printf "  %-16s %s\n", a[1], $2 }'
    default_listen=$(ip -4 -o addr show scope global | awk '$2 !~ /^(docker|br-|veth)/ { split($4, a, "/"); print a[1]; exit }')
    ask TITANIUM_LISTEN "Address" "$default_listen"
    listen=$answer
    case $listen in
        0.0.0.0 | "") fail "choose one address, not 0.0.0.0" ;;
    esac
    ip -4 -o addr show | awk '{ split($4, a, "/"); print a[1] }' | grep -qx "$listen" ||
        fail "$listen is not an address of this computer"
    if [ -n "$(ss -ltnH "sport = :$port")" ]; then
        fail "port $port is already in use"
    fi

    say "Folders"
    ask TITANIUM_APPDATA "Database and key (SSD)" /opt/appdata/titanium-server
    appdata=$answer
    ask TITANIUM_DATA "Vault files" /srv/titanium-server/data
    data=$answer
    check_path "$stack"
    check_path "$appdata"
    check_path "$data"
    for dir in "$appdata/state" "$data"; do
        if [ -e "$dir" ] && [ -n "$(ls -A "$dir")" ]; then
            fail "$dir is not empty. Choose another folder or remove what is left of an earlier installation."
        fi
    done
    check_disk "$appdata" 500 "the database"
    check_disk "$data" 5120 "vault files"
    [ "$(stat -f -c %T "$(existing "$data")")" = btrfs ] ||
        echo "Tip: on Btrfs the readable copy of the files shares space with the stored versions."

    pull

    say "Writing $stack"
    install -d -m 755 "$stack" "$appdata" "$appdata/host"
    install -d -o 10001 -g 10001 -m 700 "$appdata/state" "$data"
    if [ -f "$script_dir/compose.yml" ] && grep -q '^name: titanium-server$' "$script_dir/compose.yml"; then
        cp "$script_dir/compose.yml" "$stack/compose.yml"
    else
        command -v curl > /dev/null || fail "curl is needed to download compose.yml"
        curl -fsSL "$compose_url" -o "$stack/compose.yml" || fail "could not download $compose_url"
    fi
    cat > "$stack/.env" << EOF
# Written by install.sh on $(date -u +%Y-%m-%d). Description: env.example.
TITANIUM_IMAGE=$pinned
TITANIUM_LISTEN=$listen
TITANIUM_STATE_DIR=$appdata/state
TITANIUM_DATA_DIR=$data
TITANIUM_HOST_DIR=$appdata/host
EOF

    start || fail "the server did not start. Stop it with: cd $stack && docker compose down"

    ask TITANIUM_PAIR "Print a pairing code for the first administrator now? (yes/no)" yes
    if [ "$answer" = yes ] || [ "$answer" = y ]; then
        say "Pairing code"
        echo "Paste it in the app: Sync (in the sidebar, under the vault name). It works once. Do not share it."
        compose exec -T titanium-server titanium-server pair-admin --address "$listen:$port"
    fi

    say "Done"
    cat << EOF
Server files: $stack
New pairing code: cd $stack && sudo docker compose exec titanium-server titanium-server pair-admin --address $listen:$port
Update:           sudo sh $0 update
Back up $data and $appdata/state. Optional host status for the server panel: deploy/README.md.
EOF
}

update_server() {
    check_host update
    [ -f "$stack/.env" ] || fail "no installation in $stack (set TITANIUM_STACK if it is elsewhere)"
    current=$(sed -n 's/^TITANIUM_IMAGE=//p' "$stack/.env")
    echo "Current image: $current"
    pull
    if [ "$pinned" = "$current" ]; then
        echo "Already up to date."
        return 0
    fi

    say "Exporting the database"
    if [ -n "$(compose ps -q --status running titanium-server)" ]; then
        compose exec -T titanium-server titanium-server export-db
    else
        compose run --rm titanium-server export-db
    fi || fail "the export failed. Nothing was changed."

    cp -p "$stack/.env" "$stack/.env.previous"
    sed "s|^TITANIUM_IMAGE=.*|TITANIUM_IMAGE=$pinned|" "$stack/.env.previous" > "$stack/.env.new"
    mv "$stack/.env.new" "$stack/.env"
    if ! start; then
        cat >&2 << EOF

ERROR: the new version did not start. The old image is still on this computer.
To go back:
  cd $stack && sudo cp .env.previous .env && sudo docker compose up -d --wait
If the update changed the database format, also restore the export (deploy/README.md).
EOF
        exit 1
    fi
    say "Updated"
    echo "Previous settings: $stack/.env.previous. Keep the old image until the new one works."
}

case ${1:-install} in
    install) install_server ;;
    update) update_server ;;
    *) fail "unknown command: $1 (use: install or update)" ;;
esac
