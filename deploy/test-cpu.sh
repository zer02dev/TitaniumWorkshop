#!/bin/sh
# Uruchamia testy e2e z programem z obrazu w emulatorze Core 2 Duo.
# Użycie (Linux): deploy/test-cpu.sh <folder z rozpakowanym obrazem>
# Wymaga: cargo, qemu-user, kompilatora x86_64-linux-gnu-gcc.
set -eu
root=$(cd "${1:?podaj folder z rozpakowanym obrazem}" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# Najpierw sprawdzamy emulator: nowsza instrukcja musi zatrzymać program.
echo 'int main(void) { unsigned a = 7; __asm__ volatile("popcnt %0, %0" : "+r"(a)); return a != 3; }' > "$tmp/new.c"
x86_64-linux-gnu-gcc -static -O1 "$tmp/new.c" -o "$tmp/new"
qemu-x86_64 -cpu max "$tmp/new"
if qemu-x86_64 -cpu core2duo "$tmp/new" 2>/dev/null; then
    echo "BŁĄD: emulator nie blokuje nowszych instrukcji" >&2
    exit 1
fi
echo "Emulator blokuje nowsze instrukcje."

printf '#!/bin/sh\nexec qemu-x86_64 -cpu core2duo -L "%s" "%s/usr/local/bin/titanium-server" "$@"\n' "$root" "$root" > "$tmp/server"
chmod +x "$tmp/server"
"$tmp/server" help | head -1
TW_SERVER_BIN="$tmp/server" cargo test --locked -p titanium-server --test e2e -- --test-threads 2
