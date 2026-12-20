"""Offline dispatcher for a dedicated Linux host. Never executes a submission locally."""
import argparse
import json
import os
import re
import subprocess
import sys
import uuid
from pathlib import Path


class CleanupError(RuntimeError):
    """The host must be checked before starting another container."""


def arguments(name, image, memory):
    return [
        "docker", "run", "--pull=never", "--name", name, "--runtime=runsc",
        "--network=none", "--read-only", "--cap-drop=ALL",
        "--security-opt=no-new-privileges", "--user=65534:65534",
        "--cpus=1", "--memory=%dm" % memory, "--memory-swap=%dm" % memory,
        "--pids-limit=64", "--ulimit=nofile=128:128", "--ulimit=core=0:0",
        "--tmpfs=/work:rw,exec,nosuid,nodev,size=64m,mode=1777",
        "--log-driver=none", "--init", "-i", "sha256:" + image,
    ]


def run_case(packet, source, text):
    name = "examplate-" + uuid.uuid4().hex
    fault = {"status": "system", "detail": "隔离环境未就绪或返回异常"}
    payload = dict(language=packet["language"], source=source, files=packet["files"],
                   input=text, seconds=packet["seconds"])
    try:
        p = subprocess.run(arguments(name, packet["image"], packet["memory"]),
                           input=json.dumps(payload, ensure_ascii=False).encode(),
                           stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                           timeout=packet["seconds"] + 15)
        if p.returncode or len(p.stdout) > 110000:
            return fault
        r = json.loads(p.stdout)
        if not isinstance(r, dict) or r.get("status") not in (
                "ok", "compile", "runtime", "limit", "timeout", "system"):
            return fault
        if (r.keys() - {"status", "output", "detail"}
                or not isinstance(r.get("detail", ""), str)
                or len(r.get("detail", "").encode()) > 512
                or not isinstance(r.get("output", ""), str)
                or (r["status"] == "ok" and "output" not in r)):
            return fault
        if len(r.get("output", "").encode()) > 16384:
            return {"status": "limit"} if r["status"] == "ok" else fault
        return r
    except (OSError, subprocess.SubprocessError, ValueError, AttributeError, TypeError):
        return fault
    finally:
        try:
            cleanup = subprocess.run(["docker", "rm", "-f", name], capture_output=True, timeout=10)
        except (OSError, subprocess.SubprocessError) as exc:
            raise CleanupError(name) from exc
        if cleanup.returncode:
            raise CleanupError(name)


def process(packet, image, reference=None):
    if not re.fullmatch("[a-f0-9]{64}", image) or packet["image"] != image:
        raise ValueError("镜像与本机可信版本不符")
    if (packet["protocol"] != 1 or not 1 <= len(packet["tasks"]) <= 8
            or not 1 <= len(packet["inputs"]) <= 64
            or not 128 <= packet["memory"] <= 2048 or not 1 <= packet["seconds"] <= 60):
        raise ValueError("任务格式或资源限制无效")
    rows = []
    stopped = False
    for task in packet["tasks"]:
        source = task["source"]
        if source is None:
            if reference is None:
                raise ValueError("验证包必须指定独立参考实现")
            source = reference
        results = []
        for text in packet["inputs"]:
            if stopped:
                results.append(dict(status="system", detail="本批已停止，检查判题机后重试"))
                continue
            try:
                results.append(run_case(packet, source, text))
            except CleanupError as exc:
                print(f"容器清理未确认，请检查 {exc}", file=sys.stderr)
                results.append(dict(status="system", detail="容器清理未确认，请检查判题机"))
                stopped = True
        rows.append(dict(token=task["token"], results=results))
    return {"rows": rows}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("packet", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--image", required=True)
    parser.add_argument("--reference", type=Path)
    args = parser.parse_args()
    if sys.platform != "linux" or os.environ.get("DOCKER_HOST"):
        sys.exit("仅允许在配置本地 runsc 的独立 Linux 判题机运行")
    data = json.loads(args.packet.read_text(encoding="utf8"))
    ref = args.reference.read_text(encoding="utf8") if args.reference else None
    if ref is not None and data["language"] == "Solidity":
        ref = json.loads(ref)
    result = process(data, args.image, ref)
    with args.destination.open("x", encoding="utf8") as dest:
        json.dump(result, dest, ensure_ascii=False)
