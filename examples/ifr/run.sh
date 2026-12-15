#!/usr/bin/env bash
# Two robots, each with its own Interface Repository, and a central tool
# that reads both (examples/ifr/README.md). The robots are processes on
# this host with IFRs on two ports, standing for two hosts.
#
#   examples/ifr/run.sh
#
# Needs on PATH: python with the rustorb package, rustorb-idl and
# rustorb-ifr2idl (pip install rustorb rustorb-idl). RUSTORB_IFR is the
# rustorb-ifr binary (default: cargo build --release -p rustorb-ifr).
# The output of the tool is compared with expected.txt.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
work="$root/build/examples/ifr"
port_a="${IFR_PORT_A:-22809}"
port_b="${IFR_PORT_B:-22810}"
rm -rf "$work" && mkdir -p "$work/data/arm" "$work/data/base" "$work/gen"

if [ -z "${RUSTORB_IFR:-}" ]; then
  cargo build --release --locked --manifest-path "$root/Cargo.toml" -p rustorb-ifr --bin rustorb-ifr
  RUSTORB_IFR="$root/target/release/rustorb-ifr"
fi

pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done; }
trap cleanup EXIT

wait_for() {  # wait_for FILE PATTERN
  for _ in $(seq 100); do
    grep -q "$2" "$1" 2>/dev/null && return 0
    sleep 0.1
  done
  echo "timed out waiting for '$2' in $1" >&2; cat "$1" >&2; exit 1
}

# 1. Each robot turns the IDL it uses into an IFR data file and serves it.
rustorb-idl -bifr -C "$work/data/arm" -I "$here/idl/arm" "$here/idl/arm/MyService.idl"
rustorb-idl -bifr -C "$work/data/base" -I "$here/idl/base" "$here/idl/base/Velocity.idl"
"$RUSTORB_IFR" -start "$port_a" -load-dir "$work/data/arm" > "$work/ifr-arm.log" 2>&1 &
pids+=($!)
"$RUSTORB_IFR" -start "$port_b" -load-dir "$work/data/base" > "$work/ifr-base.log" 2>&1 &
pids+=($!)
ifr_a="corbaloc::localhost:$port_a/InterfaceRepository"
ifr_b="corbaloc::localhost:$port_b/InterfaceRepository"

# The arm serves its service port (with stubs of its own IDL).
rustorb-idl -bpython -C "$work/gen" -I "$here/idl/arm" "$here/idl/arm/BasicTypes.idl" "$here/idl/arm/MyService.idl"
PYTHONPATH="$work/gen" python "$here/arm.py" "$work/arm.json" > "$work/arm.log" 2>&1 &
pids+=($!)
wait_for "$work/arm.log" "arm: ready"

# 2. The tool: port types through each robot's IFR, a DII call.
python "$here/tool.py" --robot arm "$ifr_a" "$work/arm.json" \
                       --robot base "$ifr_b" "$here/base.json" | tee "$work/tool.txt"
diff -u "$here/expected.txt" "$work/tool.txt"

# 3. The IDL of both robots, merged, and stubs made from it.
rustorb-ifr2idl -o "$work/merged" "$ifr_a" "$ifr_b"
ls "$work/merged"
rustorb-idl -bpython -C "$work/merged-gen" -I "$work/merged" "$work/merged"/*.idl
echo "ifr example: OK"
