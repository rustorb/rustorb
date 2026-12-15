#!/usr/bin/env bash
# Regenerates the stubs of the runtime in src/main/java with rustorb-idl
# -bjava: the CosNaming ones (org.omg.CosNaming), the classes of
# org.omg.Messaging for callback AMI (but ExceptionHolder, written by hand),
# and org.omg.IOP,
# org.omg.Dynamic and org.omg.PortableInterceptor with the few
# org.omg.CORBA classes they need that the runtime does not write by hand
# (from idl/PortableInterceptor.idl), and the Interface Repository classes
# of org.omg.CORBA (Repository, InterfaceDef, ... and StructMember,
# UnionMember, ValueMember, which ORB.create_struct_tc and the other
# TypeCode factories take) from rustorb-ifr's InterfaceRepository.idl. Needs rustorb-idl importable (tools/rustorb-idl.txt) (or
# IDL_PARSER_DIR set to a checkout of it). CI checks that the committed stubs
# are up to date (it runs this and git diff).
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$here/.."
out="${1:-$here/src/main/java}"
pythonpath="${RUSTORB_IDL_DIR:+$RUSTORB_IDL_DIR/python}"
[ -n "${IDL_PARSER_DIR:-}" ] && pythonpath="$IDL_PARSER_DIR${pythonpath:+:$pythonpath}"
idl() {
  PYTHONPATH="$pythonpath${PYTHONPATH:+${pythonpath:+:}$PYTHONPATH}" python3 -m rustorb_idl -bjava \
    -Wbpackage=org.omg "$@"
}

rm -rf "$out/org/omg/CosNaming"
idl -C "$out" "$root/tests/mapping/idl/CosNaming.idl"

# The CORBA classes of the generated ones that the runtime lacks.
# (ParameterMode and RepositoryIdHelper come from the Interface Repository
# below.)
corba=(OctetSeqHelper PolicyTypeHelper StringSeqHelper StringSeqHolder)
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
idl -C "$tmp" "$here/idl/PortableInterceptor.idl"
for pkg in IOP Dynamic PortableInterceptor; do
  rm -rf "$out/org/omg/$pkg"
  cp -R "$tmp/org/omg/$pkg" "$out/org/omg/$pkg"
done
for c in "${corba[@]}"; do
  cp "$tmp/org/omg/CORBA/$c.java" "$out/org/omg/CORBA/$c.java"
done

# The Interface Repository: every class and package of the IDL (its
# ParameterMode is also PortableInterceptor's).
ir="$(mktemp -d)"
trap 'rm -rf "$tmp" "$ir"' EXIT
idl -C "$ir" "$root/crates/rustorb-ifr/idl/InterfaceRepository.idl"
for d in "$ir"/org/omg/CORBA/*Package; do
  rm -rf "$out/org/omg/CORBA/$(basename "$d")"
done
cp -R "$ir/org/omg/CORBA/." "$out/org/omg/CORBA/"

# Messaging.idl of rustorb-idl (-Wbami): ReplyHandler and the classes of
# ExceptionHolder but the valuetype itself.
idl_dir="$(PYTHONPATH="$pythonpath${PYTHONPATH:+${pythonpath:+:}$PYTHONPATH}" python3 -m rustorb_idl --idl-dir)"
msg="$(mktemp -d)"
trap 'rm -rf "$tmp" "$ir" "$msg"' EXIT
idl -C "$msg" "$idl_dir/Messaging.idl"
for c in ReplyHandler ReplyHandlerHelper ReplyHandlerHolder ReplyHandlerOperations \
         ReplyHandlerPOA ReplyHandlerPOATie _ReplyHandlerStub \
         ExceptionHolderHelper ExceptionHolderHolder ExceptionHolderDefaultFactory; do
  cp "$msg/org/omg/Messaging/$c.java" "$out/org/omg/Messaging/$c.java"
done
