"""Request a short exclusive profiling slot. Run commands from the worktree root."""
import os, subprocess, sys, time, signal
from pathlib import Path

slot = Path(os.getenv('ARCH16_QUIET_DIR','/tmp/claude-0/s/208457560084/scratchpad'))
req, grant = slot / 'quiet-request', slot / 'quiet-granted'
while True:
    while grant.exists() or req.exists():
        time.sleep(1)
    try:
        with req.open('x') as f:
            f.write('perf-runtime\n')
        break
    except FileExistsError:
        pass
print('requested', flush=True)
try:
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    while not grant.exists():
        time.sleep(1)
    print('granted', flush=True)
    job = subprocess.Popen(sys.argv[1:], start_new_session=True, env=dict(os.environ, ARCH17_GRANTED='1'))
    try:
        deadline = time.monotonic() + 830
        while job.poll() is None:
            if time.monotonic() > deadline or not grant.exists():
                raise RuntimeError('Profiling slot expired')
            time.sleep(0.5)
        sys.exit(job.returncode)
    finally:
        if job.poll() is None:
            os.killpg(job.pid, signal.SIGKILL)
            job.wait()
finally:
    if req.exists() and req.read_text().strip() == 'perf-runtime':
        req.unlink()
