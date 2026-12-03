#!/usr/bin/env python3
"""Counts the work of one call on each side with `perf stat` (Linux): the
user-space and kernel instructions and cycles of the client and of the
server per call, for the speed work (docs/perf-plan.md, "1 回あたりの命令数").

    percall.py [--impls rustorb,omniorbcpp] [--cases ping,oneway]
               [--seconds S] [--repeat N] [--bin IMPL=PATH] [--json FILE]

Instructions per call vary by about 0.1% from run to run on an idle
machine, against 5–10% for cycles and time, so a change of a few percent
shows in one run of this where run-bench.py needs several. Cycles and time
are printed too; compare them with run-bench.py run back to back.

Each run starts a server, attaches `perf stat` to it, and runs the client
under `perf stat` for the case. The rows are the medians of --repeat runs.
The programs are those run-bench.py builds (target/release/rustorb-bench,
interop/out/bench-build/omniorbcpp/bench): build them first with
run-bench.py, or pass --bin. omniORB is counted only from the outside (the
totals perf stat gives), per the clean-room policy.

Needs `perf` and kernel.perf_event_paranoid at 1 or lower.
"""

import argparse
import json
import os
import statistics
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
BINS = {
    "rustorb": os.path.join(ROOT, "target", "release", "rustorb-bench"),
    "omniorbcpp": os.path.join(ROOT, "interop", "out", "bench-build", "omniorbcpp", "bench"),
}
EVENTS = ["instructions:u", "cycles:u", "instructions:k", "cycles:k"]


def perf_stat(path):
    """The counts of a `perf stat -x,` output file, by event."""
    counts = {}
    with open(path) as f:
        for line in f:
            parts = line.strip().split(",")
            if len(parts) > 2 and parts[0].replace(".", "").isdigit():
                counts[parts[2]] = float(parts[0])
    return counts


def env_for(impl):
    env = dict(os.environ)
    if impl == "omniorbcpp":
        prefix = os.environ.get("OMNIORB_PREFIX")
        if prefix:
            lib = os.path.join(prefix, "lib")
            env["LD_LIBRARY_PATH"] = os.pathsep.join(
                filter(None, [lib, env.get("LD_LIBRARY_PATH")]))
    return env


def one_run(server, client, case, seconds, tmp):
    srv_bin, srv_env = server
    cli_bin, cli_env = client
    ior_path = os.path.join(tmp, "ior.txt")
    with open(ior_path, "w") as ior:
        srv = subprocess.Popen([srv_bin, "serve", "-ORBendPoint", "giop:tcp:127.0.0.1:"],
                               stdout=ior, stderr=subprocess.DEVNULL, env=srv_env)
    try:
        for _ in range(200):
            if os.path.getsize(ior_path) > 0:
                break
            time.sleep(0.025)
        ior_text = open(ior_path).read().split()[0]
        srv_stat = os.path.join(tmp, "srv.stat")
        cli_stat = os.path.join(tmp, "cli.stat")
        events = ",".join(EVENTS)
        attach = subprocess.Popen(
            ["perf", "stat", "-x,", "-e", events, "-p", str(srv.pid), "-o", srv_stat,
             "--", "sleep", str(seconds + 0.5)],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        out = subprocess.run(
            ["perf", "stat", "-x,", "-e", events, "-o", cli_stat, "--", cli_bin, "client",
             "--ior", ior_text, "--cases", case, "--seconds", str(seconds), "--warmup", "0.2"],
            capture_output=True, text=True, env=cli_env, check=True)
        attach.wait()
    finally:
        srv.kill()
        srv.wait()
    result = json.loads(out.stdout.strip().splitlines()[-1])
    # The client's counts cover the warm-up too.
    calls = result["total_calls"]
    row = {"p50_us": result.get("p50_us"), "rate": result["rate"]}
    for side, path in (("client", cli_stat), ("server", srv_stat)):
        counts = perf_stat(path)
        for ev in EVENTS:
            row[f"{side} {ev}"] = counts.get(ev, 0.0) / calls
    return row


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--impls", default="rustorb")
    ap.add_argument("--cases", default="ping,oneway")
    ap.add_argument("--seconds", type=float, default=2.0)
    ap.add_argument("--repeat", type=int, default=3)
    ap.add_argument("--bin", action="append", default=[], metavar="IMPL=PATH")
    ap.add_argument("--json")
    args = ap.parse_args()
    bins = dict(BINS)
    for b in args.bin:
        impl, path = b.split("=", 1)
        bins[impl] = path
    rows = []
    with tempfile.TemporaryDirectory() as tmp:
        for impl in args.impls.split(","):
            prog = (bins[impl], env_for(impl))
            if not os.path.exists(prog[0]):
                sys.exit(f"{prog[0]} is missing: build it with run-bench.py, or pass --bin")
            for case in args.cases.split(","):
                runs = [one_run(prog, prog, case, args.seconds, tmp) for _ in range(args.repeat)]
                med = {k: statistics.median(r[k] for r in runs if r[k] is not None)
                       for k in runs[0] if any(r[k] is not None for r in runs)}
                rows.append({"impl": impl, "case": case, **med})
    print("| impl | case | client instr u | client instr k | server instr u | server instr k "
          "| client cycles u+k | server cycles u+k | p50 µs | calls/s |")
    print("| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
    for r in rows:
        def k(side, kind):
            return r[f"{side} {kind}"]
        print(f"| {r['impl']} | {r['case']} | {k('client', 'instructions:u'):,.0f} "
              f"| {k('client', 'instructions:k'):,.0f} | {k('server', 'instructions:u'):,.0f} "
              f"| {k('server', 'instructions:k'):,.0f} "
              f"| {k('client', 'cycles:u') + k('client', 'cycles:k'):,.0f} "
              f"| {k('server', 'cycles:u') + k('server', 'cycles:k'):,.0f} "
              f"| {r.get('p50_us', 0):.2f} | {r['rate']:,.0f} |")
    if args.json:
        with open(args.json, "w") as f:
            json.dump(rows, f, indent=1)


if __name__ == "__main__":
    main()
