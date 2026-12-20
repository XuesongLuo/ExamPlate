"""V17 checks. Only for the separately provisioned Linux judge."""
import sys
import re
import os
from worker import CleanupError, run_case

if __name__ != "__main__":
    raise SystemExit("仅供命令行验收")
if (sys.platform != "linux" or os.environ.get("DOCKER_HOST") or len(sys.argv) != 2
        or not re.fullmatch("[0-9a-f]{64}", sys.argv[1])):
    sys.exit("请在独立 Linux 判题机传入受信镜像 ID")
packet = dict(image=sys.argv[1], memory=512, seconds=3, files=[])
for language, sample, status, expected in [
    ("Python", "while True: pass", "timeout", ""),
    ("Python", "print('x'*20000)", "limit", ""),
    ("C++", "int main(", "compile", ""),
    ("Java", 'class Main {public static void main(String[] args){System.out.println(6);}}', "ok", "6"),
    ("Python", "open('flag','w').close()", "ok", ""),
    ("Python", "import os; print(os.path.exists('flag'))", "ok", "False"),
    ("Python", "import os; print(os.listdir('/sys/class/net'))", "ok", "['lo']"),
]:
    try:
        result = run_case(dict(packet, language=language), sample, "")
    except CleanupError as exc:
        sys.exit(f"容器清理未确认，请检查 {exc}")
    print(language, status, result["status"])
    if result["status"] != status or result.get("output", "").strip() != expected:
        sys.exit("隔离验收未通过，请检查资源限制和实际返回状态")
