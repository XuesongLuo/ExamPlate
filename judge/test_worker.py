"""Protocol regression only. No container is started in these unit tests."""
import io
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

    @patch("worker.sys.stderr", new_callable=io.StringIO)
    @patch("worker.subprocess.run", side_effect=FileNotFoundError)
    def test_unavailable_engine(self, run, log):
        r = worker.process(self.packet, self.packet["image"])
        self.assertEqual([x["status"] for x in r["rows"][0]["results"]], ["system", "system"])
        self.assertEqual(run.call_count, 2)
        self.assertIn("容器清理未确认", log.getvalue())

    @patch("worker.sys.stderr", new_callable=io.StringIO)
    @patch("worker.subprocess.run")
    def test_cleanup_failure_stops_batch(self, run, log):
        self.packet["tasks"] = [dict(source="sample", token=str(i)) for i in range(3)]
        ok = subprocess.CompletedProcess([], 0, stdout=b'{"status":"ok","output":"42"}')
        for failure in (subprocess.CompletedProcess([], 1), subprocess.TimeoutExpired("rm", 10)):
            with self.subTest(failure=failure):
                run.reset_mock()
                run.side_effect = [ok, ok, ok, ok, ok, failure]
                rows = worker.process(self.packet, self.packet["image"])["rows"]
                self.assertEqual(run.call_count, 6)
                self.assertIn(run.call_args.args[0][-1], log.getvalue())
                self.assertEqual([r["token"] for r in rows], ["0", "1", "2"])
                self.assertEqual([[x["status"] for x in r["results"]] for r in rows],
                                 [["ok", "ok"], ["system", "system"], ["system", "system"]])

    @patch("worker.subprocess.run")
    def test_invalid_response_is_not_an_empty_answer(self, run):
        for data in (b'{"status":"ok"}', b'{"status":"ok","output":null}',
                     b'{"status":"runtime","extra":1}', b'{"status":"system","detail":42}',
                     b'{"status":"ok","output":"","detail":"' + b'x'*513 + b'"}',
                     b'{"status":"system","output":"' + b'x'*16385 + b'"}'):
            with self.subTest(data=data):
                run.return_value = subprocess.CompletedProcess([], 0, stdout=data)
                self.assertEqual(worker.run_case(self.packet, "", "")["status"], "system")

    @patch("worker.subprocess.run")
    def test_explicit_empty_output_is_valid(self, run):
        run.return_value = subprocess.CompletedProcess([], 0, stdout=b'{"status":"ok","output":""}')
        self.assertEqual(worker.run_case(self.packet, "", ""), {"status": "ok", "output": ""})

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
