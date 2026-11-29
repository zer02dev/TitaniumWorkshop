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
