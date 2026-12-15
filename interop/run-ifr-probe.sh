#!/usr/bin/env bash
# Reads rustorb's Interface Repository (rustorb-ifr) with the IFR clients of
# the other ORBs, and calls _get_interface across ORBs. Each probe's output
# is compared with expected/ifr-probe-<impl>.txt.
#
#   ./run-ifr-probe.sh [--update] [IMPL ...]
#
# --update   rewrites the expected files with the current output
#
# IMPL is omniorbpy, omniorb-cpp, jacorb, rustorb or rustorbpy (default:
# all). Started
# on one Docker network:
#
#   ifr            rustorb-ifr with the data files of
#                  crates/rustorb-ifr/tests/data (InteropTest, ValueTest,
#                  CosNaming and IfrMapping, as rustorb-idl -bifr writes
#                  them)
#   naming         omniNames
#   ifr-<orb>      an Echo server of each ORB (rustorb, rustorbpy,
#                  omniorbpy, omniorb-cpp, jacorb) with -ORBInitRef InterfaceRepository
#                  naming the ifr container, bound as ifr/<orb>
#   noifr-<orb>    the same without an InterfaceRepository, as noifr/<orb>
#
# The omniorbpy, omniorb-cpp, jacorb and rustorbpy probes
# (impls/*/ifr-probe) walk the whole repository through their ORB's own IFR
# stubs (rustorbpy: those of the rustorb Python package), call a few Repository
# and InterfaceDef operations, then call _get_interface on every server; a
# second run calls _get_interface again from a client that has no
# InterfaceRepository of its own. The rustorb probe does the
# _get_interface part. The expected files differ where the ORBs differ;
# docs/interface-repository.md ("相互接続（#307）") lists the differences.
# rustorb-ifr, the rustorb server and probe and the rustorb Python package
# are built on the host and mounted, as in run-matrix.sh.
set -euo pipefail

cd "$(dirname "$0")"
update=0
if [ "${1:-}" = "--update" ]; then
  update=1
  shift
fi
impls=("$@")
[ ${#impls[@]} -eq 0 ] && impls=(omniorbpy omniorb-cpp jacorb rustorb rustorbpy)
image=${IMAGE:-rustorb-interop-omniorb:latest}
orbs=(rustorb rustorbpy omniorbpy omniorb-cpp jacorb)

cargo build --release --locked --manifest-path ../Cargo.toml \
  -p rustorb-ifr --bin rustorb-ifr \
  -p rustorb-interop --bin rustorb-interop-server --bin rustorb-ifr-probe
mkdir -p impls/rustorb/bin out
cp ../target/release/rustorb-ifr ../target/release/rustorb-interop-server \
  ../target/release/rustorb-ifr-probe impls/rustorb/bin/
impls/rustorbpy/build.sh

network="rustorb-ifr-probe-$$"
containers=()
cleanup() {
  [ ${#containers[@]} -gt 0 ] && docker rm -f "${containers[@]}" >/dev/null 2>&1
  docker network rm "$network" >/dev/null 2>&1 || true
}
trap cleanup EXIT
docker network create "$network" >/dev/null

ifr_ref="InterfaceRepository=corbaloc::ifr:12809/InterfaceRepository"
naming_url=corbaloc::naming:2809/NameService

# start NAME COMMAND...: a detached container NAME (also its host name).
start() {
  local name=$1
  shift
  docker run -d --name "$name-$$" --hostname "$name" --network "$network" \
    --network-alias "$name" \
    -v "$PWD/impls/rustorb:/opt/interop/impls/rustorb:ro" \
    -v "$PWD/impls/rustorbpy:/opt/interop/impls/rustorbpy:ro" \
    -v "$PWD/../crates/rustorb-ifr/tests/data:/opt/interop/ifr-data:ro" \
    "$image" "$@" >/dev/null
  containers+=("$name-$$")
}

start ifr impls/rustorb/bin/rustorb-ifr -start 12809 -load-dir /opt/interop/ifr-data \
  -ORBendPointPublish giop:tcp:ifr:12809
start naming run-omninames 2809
sleep 1
for orb in "${orbs[@]}"; do
  start "ifr-$orb" "impls/$orb/server" --naming "$naming_url" --name "ifr/$orb" \
    --host "ifr-$orb" --port 2810 -ORBInitRef "$ifr_ref"
  start "noifr-$orb" "impls/$orb/server" --naming "$naming_url" --name "noifr/$orb" \
    --host "noifr-$orb" --port 2810
done

# Every server has bound its name once it prints "server ready".
for orb in "${orbs[@]}"; do
  for prefix in ifr noifr; do
    for _ in $(seq 150); do
      docker logs "$prefix-$orb-$$" 2>&1 | grep -q "server ready" && break
      sleep 0.2
    done
    docker logs "$prefix-$orb-$$" 2>&1 | grep -q "server ready" || {
      echo "the server $prefix-$orb did not start:" >&2
      docker logs "$prefix-$orb-$$" >&2
      exit 1
    }
  done
done

objects=()
for orb in "${orbs[@]}"; do objects+=("ifr/$orb"); done
for orb in "${orbs[@]}"; do objects+=("noifr/$orb"); done

probe() {
  docker run --rm --network "$network" \
    -v "$PWD/impls/rustorb:/opt/interop/impls/rustorb:ro" \
    -v "$PWD/impls/rustorbpy:/opt/interop/impls/rustorbpy:ro" "$image" \
    "impls/$1/ifr-probe" "${@:2}"
}

failed=0
for impl in "${impls[@]}"; do
  expected="expected/ifr-probe-$impl.txt"
  actual="out/ifr-probe-$impl.txt"
  log="out/ifr-probe-$impl.log"
  {
    if [ "$impl" = rustorb ]; then
      probe "$impl" --naming "$naming_url" "${objects[@]}" -ORBInitRef "$ifr_ref"
    else
      probe "$impl" --dump --naming "$naming_url" "${objects[@]}" -ORBInitRef "$ifr_ref"
    fi
    echo "== the client has no InterfaceRepository"
    probe "$impl" --naming "$naming_url" "${objects[@]}"
  } > "$actual" 2> "$log" || true

  if [ $update -eq 1 ]; then
    cp "$actual" "$expected"
    echo "updated $expected"
  elif diff -u "$expected" "$actual"; then
    echo "ifr probe $impl: output matches $expected"
  else
    echo "ifr probe $impl: output differs from $expected (stderr in $log)" >&2
    failed=1
  fi
done
exit $failed
