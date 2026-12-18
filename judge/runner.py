"""Image entry point only. Input is one isolated case."""
import json
import os
import resource
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def execute(task):
    language = task["language"]
    vm = ["-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC", "-Xmx96m", "-Xss512k"]
    programs = {
        "Python": ("main.py", [], ["python3", "-I", "main.py"]),
        "Java": ("Main.java", ["javac", "-proc:none", *["-J"+x for x in vm], "Main.java"],
                 ["java", *vm, "-cp", ".", "Main"]),
        "C": ("main.c", ["gcc", "main.c", "-o", "answer"], ["./answer"]),
        "C++": ("main.cpp", ["g++", "-std=c++17", "main.cpp", "-o", "answer"], ["./answer"]),
    }
    contract = language == "Solidity"
    if contract:
        compile_cmd, run = [], ["node", "/opt/contract/check.cjs"]
        stdin = json.dumps(task).encode()
    else:
        name, compile_cmd, run = programs[language]
        Path(name).write_text(task["source"], encoding="utf8")
        stdin = task["input"].encode()
    end = time.monotonic() + task["seconds"]
    resource.setrlimit(resource.RLIMIT_FSIZE, (16 << 20, 16 << 20))
    for compile_step, cmd in [(True, compile_cmd), (False, run)]:
        if not cmd:
            continue
        with tempfile.TemporaryFile() as stream:
            proc = subprocess.Popen(cmd, cwd="/opt/contract" if contract else "/work",
                                    stdin=subprocess.PIPE, stdout=stream, stderr=subprocess.DEVNULL,
                                    start_new_session=True)
            try:
                proc.communicate(b"" if compile_step else stdin, timeout=max(0.01, end-time.monotonic()))
            except subprocess.TimeoutExpired:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()
                return {"status": "system" if contract else "timeout"}
            if stream.tell() > 16384 or proc.returncode == -signal.SIGXFSZ:
                return {"status": "limit"}
            if proc.returncode:
                if contract or proc.returncode < 0:
                    return {"status": "system"}
                return {"status": "compile" if compile_step else "runtime"}
            stream.seek(0)
            output = stream.read(16385).decode("utf8", errors="replace")
            if contract:
                return json.loads(output)
            if not compile_step:
                return {"status": "ok", "output": output}


if __name__ == "__main__":
    if os.getcwd() != "/work" or not Path("/.dockerenv").exists() or os.getuid() != 65534:
        sys.exit("仅限独立判题镜像")
    try:
        print(json.dumps(execute(json.load(sys.stdin))))
    except Exception:
        print(json.dumps({"status": "system", "detail": "运行环境或输入异常"}))
