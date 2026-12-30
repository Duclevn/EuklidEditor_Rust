#!/usr/bin/env python3
"""Builds every test of the workspace once, then runs the test programs one after the other, each with an end of its own.

    python3 tools/run_tests.py REPORT.txt [seconds for each program]

`cargo test -p` for one crate after the other builds much of the libraries again, because each crate asks for other features
of them; here a test that hangs costs its own time and nothing else."""
import json, subprocess, sys, time
from pathlib import Path

report = open(sys.argv[1], "w", encoding="utf-8")
LIMIT = int(sys.argv[2]) if len(sys.argv) > 2 else 600


def say(s):
    print(s, flush=True)
    print(s, file=report, flush=True)


began = time.time()
build = subprocess.Popen(["cargo", "test", "--workspace", "--no-run", "--message-format=json-render-diagnostics"], stdout=subprocess.PIPE, text=True, encoding="utf-8")
programs = []
for line in build.stdout:
    m = json.loads(line)
    if m.get("reason") == "compiler-artifact" and m.get("executable") and m["profile"]["test"]:
        programs.append((Path(m["manifest_path"]).parent, m["target"]["name"], m["executable"]))
if build.wait():
    say(f"the build failed after {time.time() - began:.0f} s")
    sys.exit(1)
say(f"built in {time.time() - began:.0f} s, {len(programs)} programs")
passed = failed = 0
for folder, name, program in sorted(programs):
    began = time.time()
    say(f"== {folder.name}: {name}")
    try:
        run = subprocess.run([program, "--show-output"], cwd=folder, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=LIMIT)
        code, out = run.returncode, run.stdout
    except subprocess.TimeoutExpired as e:
        code, out = "no end", e.stdout or b""
    out = out.decode("utf-8", "replace").replace("\r\n", "\n")
    say(out.strip())
    passed += out.count(" ... ok\n")
    if code:
        failed += 1
    say(f"== {folder.name}: {name}: ended with {code} after {time.time() - began:.0f} s")
say(f"{passed} tests passed; {failed} of {len(programs)} programs failed")
sys.exit(failed > 0)
