#!/usr/bin/env bash
# Builds the rustorb classic C++ client and server (the OMG IDL to C++
# mapping 1.3 of cpp/classic, the one OpenRTM-aist uses; basic suite) on the
# host, into bin/: the stubs and skeletons of InteropTest.idl and
# CosNaming.idl from rustorb-idl -bcxx (in gen/), linked with librustorb_ffi
# statically. run-matrix.sh runs it; rustorb-idl must be importable
# (tools/rustorb-idl.txt), or RUSTORB_IDL_DIR / IDL_PARSER_DIR set to
# checkouts. CXX picks the compiler (default g++, c++ on macOS).
#
# The binaries run in the interop image (Ubuntu 24.04), so the host needs a
# glibc no newer than that image's; libstdc++ is linked statically.
set -euo pipefail

[ -n "${INTEROP_PREBUILT:-}" ] && exit 0

here="$(cd "$(dirname "$0")" && pwd)"
root="$here/../../.."
case "$(uname -s)" in
  Darwin) cxx="${CXX:-c++}"; libs=(-framework CoreFoundation -framework Security -lpthread -lm) ;;
  *) cxx="${CXX:-g++}"; libs=(-static-libstdc++ -static-libgcc -lpthread -ldl -lm) ;;
esac

cargo build --release --locked -p rustorb-ffi --manifest-path "$root/Cargo.toml"

rm -rf "$here/gen" "$here/bin"
mkdir -p "$here/gen" "$here/bin"
pythonpath="${RUSTORB_IDL_DIR:+$RUSTORB_IDL_DIR/python}"
[ -n "${IDL_PARSER_DIR:-}" ] && pythonpath="$IDL_PARSER_DIR${pythonpath:+:$pythonpath}"
PYTHONPATH="$pythonpath" python3 -m rustorb_idl -bcxx -C "$here/gen" \
  "$root/interop/idl/InteropTest.idl" "$root/tests/mapping/idl/CosNaming.idl"

flags=(-std=c++17 -O2 -Wall -Wextra -I"$root/cpp/classic/include"
       -I"$root/crates/rustorb-ffi/include" -I"$here/gen" -I"$here")
for f in InteropTest CosNaming; do
  "$cxx" "${flags[@]}" -c "$here/gen/${f}RC.cc" -o "$here/gen/${f}RC.o"
done
objs=("$here/gen/InteropTestRC.o" "$here/gen/CosNamingRC.o")
link() {
  local out=$1
  shift
  "$cxx" "${flags[@]}" "$@" "${objs[@]}" "$root/target/release/librustorb_ffi.a" "${libs[@]}" \
    -o "$here/bin/$out"
}
link server "$here/server.cc"
link client "$here/client.cc"
