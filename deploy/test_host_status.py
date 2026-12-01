"""Testy host-status.py z podstawionymi programami: python3 deploy/test_host_status.py"""

import importlib.util
import json
import os
import stat
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("host_status", os.path.join(HERE, "host-status.py"))
host = importlib.util.module_from_spec(spec)
spec.loader.exec_module(host)

SMART = {
    "serial_number": "TAJNY-NUMER",
    "smart_status": {"passed": True},
    "temperature": {"current": 34},
    "power_on_time": {"hours": 41000},
    "ata_smart_attributes": {"table": [
        {"id": 5, "raw": {"value": 100}}, {"id": 197, "raw": {"value": 0}}, {"id": 9, "raw": {"value": 7}},
    ]},
}
STATS = "[/dev/sdb].write_io_errs    0\n[/dev/sdb].read_io_errs     2\n[/dev/sdb].corruption_errs  1\n"
SCRUB = """UUID:             123
Scrub started:    Sun Nov  1 03:00:01 2026
Status:           finished
Duration:         1:02:03
Error summary:    no errors found
"""
SHOW = "Result=success\nExecMainStatus=0\nExecMainExitTimestamp=@1795900000\n"
MINUTE = 60_000
PROC = {
    "stat": "cpu  400 0 100 8000 500 0 0 0 300 0\ncpu0 1 2 3 4 5 6 7 8 9 10\n",
    "loadavg": "0.10 0.20 0.35 1/234 5678\n",
    "uptime": "86400.00 1000.00\n",
    "meminfo": "MemTotal:        8000000 kB\nMemFree:          100000 kB\nMemAvailable:    6000000 kB\n",
}


class HostStatus(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.env = dict(host.ENV)
        host.ENV["PATH"] = self.dir.name + ":/usr/bin:/bin"
        self.addCleanup(host.ENV.update, self.env)

    def program(self, name, output, code=0):
        path = os.path.join(self.dir.name, name)
        with open(path + ".out", "w") as file:
            file.write(output)
        with open(path, "w") as file:
            file.write(f'#!/bin/sh\ncat "{path}.out"\nexit {code}\n')
        os.chmod(path, 0o755)

    def test_reads_everything(self):
        # 4 = ostrzeżenie smartctl, a nie błąd odczytu.
        self.program("smartctl", json.dumps(SMART), 4)
        disk = host.disk("SSD", "/dev/x")
        self.assertEqual((disk["healthy"], disk["temperature_c"], disk["power_on_hours"]), (True, 34, 41000))
        self.assertEqual((disk["reallocated"], disk["pending"], disk["uncorrectable"]), (100, 0, None))
        self.assertNotIn("TAJNY", json.dumps(disk))
        self.program("btrfs", STATS)
        self.assertEqual(host.btrfs("/srv")["errors"], 3)
        self.program("btrfs", SCRUB)
        result = host.btrfs("/srv")
        self.assertEqual((result["scrub_finished"], result["scrub_clean"], result["errors"]), (True, True, None))
        self.assertIsNotNone(result["scrub_started_ms"])
        self.program("systemctl", SHOW)
        self.assertEqual(host.service("a", "a.service"), {"name": "a", "finished_ms": 1795900000000, "ok": True})
        self.program("systemctl", SHOW.replace("success", "exit-code"))
        self.assertIs(host.service("a", "a.service")["ok"], False)

    def test_unknown_is_never_fine(self):
        for output, code in [("", 1), ("[]", 0), ("{", 0), ('{"smart_status": {"passed": "tak"}}', 0),
                             ('{"smart_status": 1}', 0), ("Status: aborted\nResult=success\n", 1)]:
            for name in ["smartctl", "btrfs", "systemctl"]:
                self.program(name, output, code)
            self.assertIsNone(host.disk("a", "/dev/x")["healthy"], output)
            result = host.btrfs("/srv")
            self.assertEqual((result["errors"], result["scrub_clean"]), (None, None))
            self.assertIsNone(host.service("a", "a.service")["ok"])
        # Usługa, która od startu komputera jeszcze nie działała.
        self.program("systemctl", "Result=success\nExecMainStatus=0\nExecMainExitTimestamp=\n")
        self.assertIsNone(host.service("a", "a.service")["ok"])
        host.ENV["PATH"] = "/nie-ma"
        self.assertIsNone(host.disk("a", "/dev/x")["healthy"])
        self.assertIsNone(host.snapshots("/nie-ma"))

    def test_finds_newest_snapshots(self):
        for name in ["vaults.20261128", "vaults.20261129T0000", "vaults.20261129T0000_1", "files.20261101T000000+0100",
                     "obce", "vaults.99999999"]:
            os.mkdir(os.path.join(self.dir.name, name))
        found = host.snapshots(self.dir.name)
        self.assertEqual(sorted(found), ["files", "vaults"])
        self.assertEqual(found["vaults"], host.local_ms("202611290000", "%Y%m%d%H%M"))

    def proc(self, **changed):
        old = host.PROC
        self.addCleanup(setattr, host, "PROC", old)
        host.PROC = tempfile.mkdtemp(dir=self.dir.name)
        for name, text in {**PROC, **changed}.items():
            if text is not None:
                with open(os.path.join(host.PROC, name), "w") as file:
                    file.write(text)

    def test_reads_cpu_and_memory(self):
        self.proc()
        now = 100 * MINUTE
        first = host.cpu(now, None)
        # Czas guest jest już w user, a iowait to bezczynność.
        self.assertEqual((first["busy"], first["total"], first["percent"]), (500, 9000, None))
        self.assertEqual(first["load_15"], 0.35)
        self.assertEqual(host.memory(), {"total": 8000000 * 1024, "available": 6000000 * 1024})

        self.proc(stat="cpu  600 0 150 8700 550 0 0 0 900 0\n")
        second = host.cpu(now + 15 * MINUTE, {"time_ms": now, "cpu": first})
        self.assertEqual((second["percent"], second["average_ms"]), (25.0, 15 * MINUTE))

    def test_unknown_cpu_and_memory(self):
        self.proc()
        now = 100 * MINUTE
        good = {"busy": 400, "total": 8000}
        self.assertEqual(host.cpu(now, {"time_ms": now - MINUTE, "cpu": good})["percent"], 10.0)
        for previous in [None, [], "x", {}, {"time_ms": now - MINUTE}, {"time_ms": now - MINUTE, "cpu": None},
                         {"time_ms": "x", "cpu": good}, {"time_ms": now - 31 * MINUTE, "cpu": good},
                         {"time_ms": now, "cpu": good}, {"time_ms": now + MINUTE, "cpu": good},
                         {"time_ms": now - MINUTE, "cpu": {"busy": 400, "total": True}},
                         {"time_ms": now - MINUTE, "cpu": {"busy": 600, "total": 8000}},
                         {"time_ms": now - MINUTE, "cpu": {"busy": 500, "total": 9000}},
                         {"time_ms": now - MINUTE, "cpu": {"busy": 400, "total": 9500}}]:
            self.assertIsNone(host.cpu(now, previous)["percent"], previous)
        # Restart między pomiarami, choć liczniki są już większe niż poprzednio.
        for uptime in ["30.00 10.00\n", "", None]:
            self.proc(uptime=uptime)
            self.assertIsNone(host.cpu(now, {"time_ms": now - MINUTE, "cpu": good})["percent"])
        for text in [None, "", "cpu  1 2 3\n", "cpu x\n"]:
            self.proc(stat=text, loadavg=text, meminfo=text)
            result = host.cpu(now, {"time_ms": now - MINUTE, "cpu": good})
            self.assertEqual((result["percent"], result["total"], result["load_15"]), (None, None, None))
            self.assertEqual(host.memory(), {"total": None, "available": None})
        self.proc(meminfo="MemTotal: 100 kB\nMemAvailable: 200 kB\n")
        self.assertIsNone(host.memory()["available"])

    def test_uses_the_previous_file(self):
        target = os.path.join(self.dir.name, "status.json")
        settings = os.path.join(self.dir.name, "settings.json")
        with open(settings, "w") as file:
            file.write("{}")
        self.addCleanup(setattr, host.sys, "argv", host.sys.argv)
        host.sys.argv = ["host-status.py", settings, target]
        now = host.time.time
        self.addCleanup(setattr, host.time, "time", now)

        def result(minute):
            host.time.time = lambda: 1_800_000_000 + minute * 60
            host.main()
            with open(target) as file:
                return json.load(file)["cpu"]["percent"]

        self.proc()
        self.assertIsNone(result(0))
        self.proc(stat="cpu  600 0 150 8700 550 0 0 0 900 0\n")
        self.assertEqual(result(15), 25.0)
        for damaged in ["", "{", "[]", "[" * 60_000]:
            with open(target, "w") as file:
                file.write(damaged)
            self.assertIsNone(result(16))

    def test_replaces_the_file_at_once(self):
        target = os.path.join(self.dir.name, "status.json")
        for config in [{}, {"disks": {"SSD": "/dev/x"}, "btrfs": ["/srv"], "snapshots": "/x", "services": {"a": "b"}}]:
            host.write(host.collect(config), target)
            with open(target) as file:
                self.assertIsInstance(json.load(file)["time_ms"], int)
        self.assertEqual(stat.S_IMODE(os.stat(target).st_mode), 0o644)
        with self.assertRaises(SystemExit):
            host.write({"x": "x" * host.MAX_SIZE}, target)
        self.assertEqual(sorted(os.listdir(self.dir.name)), ["status.json"])


if __name__ == "__main__":
    unittest.main()
