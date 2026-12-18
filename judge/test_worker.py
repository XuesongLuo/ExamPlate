"""Protocol regression only. No container is started in these unit tests."""
import subprocess
import unittest
from unittest.mock import patch
import worker


class WorkerTest(unittest.TestCase):
    def setUp(self):
        self.packet = dict(protocol=1, image="a"*64, seconds=4, memory=512,
                           tasks=[dict(source="sample", token="local")],
                           language="Java", inputs=["one", "two"], files=[])

    @patch("worker.subprocess.run")
    def test_isolation_parameters(self, run):
        run.return_value = subprocess.CompletedProcess([], 0, stdout=b'{"status":"ok","output":"42"}')
        r = worker.process(self.packet, self.packet["image"])
        self.assertEqual(len(r["rows"][0]["results"]), 2)
        names = set()
        for start, stop in zip(run.call_args_list[::2], run.call_args_list[1::2]):
            cmd = start.args[0]
            self.assertTrue({"--network=none", "--runtime=runsc", "--read-only",
                             "--cap-drop=ALL", "--pull=never", "--memory=512m",
                             "--pids-limit=64"}.issubset(cmd))
            self.assertNotIn("sample", cmd)
            name = cmd[cmd.index("--name")+1]
            self.assertEqual(stop.args[0], ["docker", "rm", "-f", name])
            names.add(name)
        self.assertEqual(len(names), 2)

    @patch("worker.subprocess.run", side_effect=FileNotFoundError)
    def test_unavailable_engine(self, run):
        r = worker.process(self.packet, self.packet["image"])
        self.assertEqual([x["status"] for x in r["rows"][0]["results"]], ["system", "system"])

    @patch("worker.subprocess.run")
    def test_mismatch(self, run):
        with self.assertRaises(ValueError):
            worker.process(self.packet, "b"*64)
        self.packet["tasks"][0]["source"] = None
        with self.assertRaises(ValueError):
            worker.process(self.packet, self.packet["image"])
        run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
