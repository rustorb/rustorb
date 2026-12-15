#!/usr/bin/env bash
# Regenerates python/rustorb/ir_idl.py, the Interface Repository stubs of
# rustorb.CORBA (the standard Python mapping puts the IFR types and
# interfaces into the CORBA module), from the IFR IDL that rustorb-ifr
# serves (crates/rustorb-ifr/idl/InterfaceRepository.idl). Needs the pinned
# rustorb-idl importable (pip install -r tools/rustorb-idl.txt, or
# RUSTORB_IDL_DIR set to a rustorb-idl checkout). The Python tests
# (python/tests/test_ifr.py) check that the committed file is up to date.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$here/.."
pythonpath="${RUSTORB_IDL_DIR:+$RUSTORB_IDL_DIR/python}"
[ -n "${IDL_PARSER_DIR:-}" ] && pythonpath="$IDL_PARSER_DIR${pythonpath:+:$pythonpath}"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
PYTHONPATH="$pythonpath${PYTHONPATH:+${pythonpath:+:}$PYTHONPATH}" python3 -m rustorb_idl -bpython -C "$out" \
  "$root/crates/rustorb-ifr/idl/InterfaceRepository.idl"
# Only the *_idl.py file: rustorb.CORBA and rustorb.CORBA__POA are the
# packages of the CORBA module (CORBA._NP_load_ir loads it into them).
cp "$out/InterfaceRepository_idl.py" "$here/rustorb/ir_idl.py"
