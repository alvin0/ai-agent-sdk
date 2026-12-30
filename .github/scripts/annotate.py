"""GitHub Actions run shell. Keep complete logs local to the job and annotate failures."""
import os
import re
import subprocess
import sys
import tempfile

ANSI = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")
PROBLEM = re.compile(
    r"^(?:error\b|fatal\b|FAIL\b|failure:|Traceback|× |✖ |Diff in |thread .* panicked|"
    r"\S*Error:|.*\berror TS\d+:|.*\berror\[|.*\s+error\s+\S|.*: line \d+:)", re.I
)
CARGO = re.compile(r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored;")
VITEST = re.compile(r"^Tests\s+(.+)\s+\(\d+\)")


def quote(text):
    return text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def annotate(level, message):
    title = quote(os.getenv("CHECK_NAME") or os.getenv("GITHUB_JOB", "CI"))
    title = title.replace(",", "%2C").replace(":", "%3A")
    prefix = f"::{level} title={title}::"
    print((prefix + quote(message))[:4000], flush=True)


def summarize(lines):
    totals = [0, 0, 0]
    cargo = False
    for line in lines:
        if match := VITEST.match(line):
            counts = dict((label, int(n)) for n, label in re.findall(r"(\d+) (\w+)", match[1]))
            skipped = counts.get("skipped", 0) + counts.get("todo", 0)
            annotate("notice", f"Vitest {counts.get('passed', 0)} passed, {counts.get('failed', 0)} failed, {skipped} skipped")
        elif match := CARGO.search(line):
            cargo = True
            totals = [a + int(b) for a, b in zip(totals, match.groups())]
    if cargo:
        annotate("notice", "Cargo {} passed, {} failed, {} skipped".format(*totals))


def failures(lines, remaining):
    seen = set()
    for i, line in enumerate(lines):
        if remaining <= 0:
            return
        if line in seen or not PROBLEM.match(line) or line.startswith("error: could not compile"):
            continue
        seen.add(line)
        annotate("error", "\n".join(lines[i:i + 12]))
        remaining -= 1
    if not seen and remaining:
        annotate("error", "\n".join(lines[-16:]) or "Command failed without output")


def main():
    lines = []
    reported = 0
    with tempfile.NamedTemporaryFile(dir=os.getenv("RUNNER_TEMP"), delete=False, suffix=".log") as log:
        print(f"Step log {log.name}", flush=True)
        cmd = ["bash", "--noprofile", "--norc", "-eo", "pipefail", sys.argv[1]]
        with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as child:
            for raw in child.stdout:
                log.write(raw)
                line = ANSI.sub("", raw.decode(errors="replace")).strip()
                if line.startswith(("::error ", "::error::")):
                    # Vitest's GitHub reporter already supplies source locations.
                    reported += 1
                    if reported <= 10:
                        print(line[:4000], flush=True)
                else:
                    sys.stdout.buffer.write(raw)
                    sys.stdout.flush()
                    if line:
                        lines.append(line)
    summarize(lines)
    if child.returncode:
        failures(lines, 10 - min(10, reported))
    return child.returncode


if __name__ == "__main__":
    raise SystemExit(main())
