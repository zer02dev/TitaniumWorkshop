#!/usr/bin/env python3
"""Zapisuje stan komputera dla panelu serwera.

Uruchamia go systemd jako root. Serwer w kontenerze tylko czyta wynik.
Skrypt niczego nie naprawia ani nie włącza. Czego nie udało się sprawdzić,
to `null`, czyli „nieznane”, a nigdy „w porządku”. Nie zapisuje numerów
seryjnych ani treści logów.

Użycie: host-status.py <ustawienia.json> <status.json>
"""

import json
import os
import re
import subprocess
import sys
import tempfile
import time
from datetime import datetime

MAX_SIZE = 64 * 1024
PROC = "/proc"
# Po dłuższej przerwie średnie użycie procesora nic nie mówi o obecnym stanie.
MAX_AVERAGE_MS = 30 * 60 * 1000
# Ustawienia z wyjścia programów zależą od języka.
ENV = {"PATH": os.environ.get("PATH", "/usr/sbin:/usr/bin:/sbin:/bin"), "LC_ALL": "C"}


def run(*command, ok=(0,)):
    """Wynik programu albo None. Nic nie przechodzi przez powłokę."""
    try:
        done = subprocess.run(command, capture_output=True, text=True, errors="replace",
                              env=ENV, timeout=30, stdin=subprocess.DEVNULL)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return done.stdout if ok is None or done.returncode in ok else None


def number(value):
    return value if isinstance(value, int) and not isinstance(value, bool) else None


def disk(name, device):
    out = {"name": name, "healthy": None, "temperature_c": None, "power_on_hours": None,
           "reallocated": None, "pending": None, "uncorrectable": None}
    # Kod wyjścia smartctl to zestaw ostrzeżeń, więc liczy się sam wynik.
    # `standby` nie budzi uśpionego dysku.
    text = run("smartctl", "--json", "-n", "standby", "-H", "-A", device, ok=None)
    try:
        data = json.loads(text or "")
        passed = data.get("smart_status", {}).get("passed")
        out["healthy"] = passed if isinstance(passed, bool) else None
        out["temperature_c"] = number(data.get("temperature", {}).get("current"))
        out["power_on_hours"] = number(data.get("power_on_time", {}).get("hours"))
        ids = {5: "reallocated", 197: "pending", 198: "uncorrectable"}
        for row in data.get("ata_smart_attributes", {}).get("table", []):
            if row.get("id") in ids:
                out[ids[row["id"]]] = number(row.get("raw", {}).get("value"))
    except (ValueError, AttributeError, TypeError):
        pass
    return out


def local_ms(text, pattern):
    try:
        return int(datetime.strptime(text, pattern).timestamp() * 1000)
    except (ValueError, OverflowError, OSError):
        return None


def btrfs(path):
    out = {"path": path, "errors": None, "scrub_started_ms": None, "scrub_finished": None, "scrub_clean": None}
    stats = run("btrfs", "device", "stats", path) or ""
    counts = re.findall(r"^\[.+\]\.\w+_errs\s+(\d+)$", stats, re.M)
    if counts:
        out["errors"] = sum(map(int, counts))
    scrub = dict(re.findall(r"^\s*([A-Za-z ]+):\s+(.+?)\s*$", run("btrfs", "scrub", "status", path) or "", re.M))
    out["scrub_started_ms"] = local_ms(scrub.get("Scrub started", ""), "%a %b %d %H:%M:%S %Y")
    if "Status" in scrub:
        out["scrub_finished"] = scrub["Status"] == "finished"
    if "Error summary" in scrub:
        out["scrub_clean"] = scrub["Error summary"] == "no errors found"
    return out


def snapshots(path):
    """Najnowsza migawka każdego subwolumenu według nazw nadanych przez btrbk."""
    newest = {}
    try:
        names = os.listdir(path)
    except OSError:
        return None
    for name in names:
        match = re.fullmatch(r"([\w-]{1,64})\.(\d{8})(?:T(\d{4}))?(?:\d{2})?(?:[+-]\d{4})?(?:_\d+)?", name)
        if match:
            taken = local_ms(match[2] + (match[3] or "0000"), "%Y%m%d%H%M")
            if taken is not None:
                newest[match[1]] = max(taken, newest.get(match[1], 0))
    return newest


def service(name, unit):
    """Ostatnie uruchomienie usługi. Po restarcie komputera bywa nieznane."""
    out = {"name": name, "finished_ms": None, "ok": None}
    text = run("systemctl", "show", "--timestamp=unix", "-p", "Result,ExecMainStatus,ExecMainExitTimestamp",
               "--", unit)
    values = dict(line.split("=", 1) for line in (text or "").splitlines() if "=" in line)
    finished = re.fullmatch(r"@(\d{1,12})", values.get("ExecMainExitTimestamp", ""))
    if finished and int(finished[1]) > 0:
        out["finished_ms"] = int(finished[1]) * 1000
        out["ok"] = values.get("Result") == "success" and values.get("ExecMainStatus") == "0"
    return out


def proc(name):
    try:
        with open(os.path.join(PROC, name), encoding="ascii", errors="replace") as file:
            return file.read()
    except OSError:
        return ""


def cpu(now, previous):
    """Średnie użycie od poprzedniego uruchomienia. Krótki pomiar mierzyłby głównie sam skrypt."""
    out = {"percent": None, "average_ms": None, "load_15": None, "threads": os.cpu_count(),
           "busy": None, "total": None}
    load = re.match(r"\S+ \S+ (\d{1,6}\.\d+) ", proc("loadavg"))
    if load:
        out["load_15"] = float(load[1])
    # user nice system idle iowait irq softirq steal. Dalsze pola (guest) są już w user i nice.
    times = re.match(r"cpu +(\d+(?: \d+){7})", proc("stat"))
    if not times:
        return out
    times = [int(n) for n in times[1].split()]
    out["total"] = sum(times)
    out["busy"] = out["total"] - times[3] - times[4]
    try:
        elapsed = now - number(previous["time_ms"])
        total = out["total"] - number(previous["cpu"]["total"])
        busy = out["busy"] - number(previous["cpu"]["busy"])
        uptime = float(proc("uptime").split()[0]) * 1000
    except (KeyError, TypeError, ValueError, IndexError):
        return out
    # Po restarcie komputera liczniki zaczynają się od zera.
    if 0 < elapsed <= min(MAX_AVERAGE_MS, uptime) and 0 <= busy <= total and total > 0:
        out["percent"] = round(100 * busy / total, 1)
        out["average_ms"] = elapsed
    return out


def memory():
    """Wolna pamięć to MemAvailable: MemFree pomija pamięć podręczną, którą system może od razu oddać."""
    found = dict(re.findall(r"^(MemTotal|MemAvailable): +(\d+) kB$", proc("meminfo"), re.M))
    out = {"total": None, "available": None}
    if len(found) == 2 and 0 < int(found["MemTotal"]) >= int(found["MemAvailable"]):
        out = {"total": int(found["MemTotal"]) * 1024, "available": int(found["MemAvailable"]) * 1024}
    return out


def read(target):
    """Poprzedni wynik albo None."""
    try:
        with open(target, encoding="utf-8") as file:
            return json.loads(file.read(MAX_SIZE))
    except (OSError, ValueError, RecursionError):
        return None


def collect(config, previous=None):
    now = int(time.time() * 1000)
    return {
        "time_ms": now,
        "cpu": cpu(now, previous),
        "memory": memory(),
        "disks": [disk(name, device) for name, device in config.get("disks", {}).items()],
        "btrfs": [btrfs(path) for path in config.get("btrfs", [])],
        "snapshots": snapshots(config["snapshots"]) if config.get("snapshots") else None,
        "services": [service(name, unit) for name, unit in config.get("services", {}).items()],
    }


def write(status, target):
    data = json.dumps(status, ensure_ascii=False).encode()
    if len(data) > MAX_SIZE:
        raise SystemExit("błąd: stan jest za duży")
    # Podmiana w całości: serwer nigdy nie przeczyta połowy pliku.
    handle, tmp = tempfile.mkstemp(dir=os.path.dirname(target), prefix=".status-")
    try:
        with os.fdopen(handle, "wb") as file:
            file.write(data)
            os.fchmod(file.fileno(), 0o644)
        os.replace(tmp, target)
    except BaseException:
        os.unlink(tmp)
        raise


def main():
    if len(sys.argv) != 3:
        raise SystemExit("użycie: host-status.py <ustawienia.json> <status.json>")
    with open(sys.argv[1], encoding="utf-8") as file:
        config = json.load(file)
    target = os.path.abspath(sys.argv[2])
    write(collect(config, read(target)), target)


if __name__ == "__main__":
    main()
