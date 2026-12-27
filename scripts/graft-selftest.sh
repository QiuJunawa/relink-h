#!/usr/bin/env bash
# Graft API layer end-to-end self-test (Linux cloud host, no Windows/Horizon needed).
#
# What it proves:
#   * graft-abi / graft-api / graft-mock-host build as no_std rlibs for x86_64-pc-windows-msvc;
#   * graft-api unit tests pass on the Linux host against the no_std mock host;
#   * docs/graft-fabric-api-map.yaml passes structural + capability checklist validation;
#   * a synthetic PE32+ baseline links all graft_* mock host symbols, a real Graft-shaped mod
#     compiles with `--extern graft=libgraft.rlib`, packs into .relink, applies, verifies;
#   * objdump sees calls from mod code to graft_debug_overlay_line / graft_chat_send /
#     graft_current_player / graft_host_call resolved to baseline addresses.
#
# What it cannot prove: Horizon's real bridge implementation and in-game execution (Windows).
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
OUT="$ROOT/target/graft-selftest"
TARGET_TRIPLE="x86_64-pc-windows-msvc"
H="$ROOT/target/release/relink-h"
HOST="$(rustc -vV | sed -n 's/^host: //p')"
SYSROOT="$(rustc --print sysroot)"
LLD="$SYSROOT/lib/rustlib/$HOST/bin/rust-lld"
if [[ ! -x "$LLD" ]]; then
  LLD="$(find "$SYSROOT" -name rust-lld -type f | head -n 1 || true)"
fi
[[ -x "$LLD" ]] || { echo "rust-lld not found under $SYSROOT"; exit 1; }

rm -rf "$OUT"
mkdir -p "$OUT"

step=0
banner() { step=$((step + 1)); echo; echo "=== [$step] $* ==="; }
pass() { echo "  [PASS] $*"; }
die() { echo "  [FAIL] $*"; exit 1; }

sym_va() {
  python3 - "$OUT/baseline.map" "$1" <<'PY'
import sys
name = sys.argv[2]
for line in open(sys.argv[1], encoding="utf-8", errors="ignore"):
    t = line.split()
    if len(t) >= 4 and t[1] == name:
        print(f"{int(t[2], 16):x}")
        raise SystemExit(0)
raise SystemExit(1)
PY
}

banner "Unit tests + map validation"
cargo test --workspace --quiet
pass "cargo test --workspace"
python3 "$ROOT/scripts/check_graft_map.py" "$ROOT/docs/graft-fabric-api-map.yaml" | tee "$OUT/map.log"
pass "Fabric → Graft mapping table"

banner "Build Windows no_std API crates + CLI"
cargo build --release -p relink-h --quiet
cargo build --release -p graft-abi -p graft-api -p graft-mock-host --target "$TARGET_TRIPLE" --quiet
cargo build -p relink-site --no-default-features --release --target "$TARGET_TRIPLE" --quiet
REL="$ROOT/target/$TARGET_TRIPLE/release"
for f in libgraft.rlib libgraft_abi.rlib libgraft_mock_host.rlib librelink_site.rlib; do
  [[ -f "$REL/$f" ]] || die "missing $REL/$f"
done
pass "graft-abi / graft-api / graft-mock-host / relink-site rlibs"

banner "Build synthetic Graft baseline (mock host symbols in map)"
rustc --edition 2024 --crate-type lib --crate-name synthetic_graft_baseline \
  --target "$TARGET_TRIPLE" -O -C panic=abort -C debuginfo=0 --emit=obj \
  --extern "relink_site=$REL/librelink_site.rlib" \
  "$ROOT/templates/synthetic-graft-baseline/src/lib.rs" -o "$OUT/baseline_main.obj"
rustc --edition 2021 --crate-type lib --crate-name graft_mock_host \
  --target "$TARGET_TRIPLE" -O -C panic=abort -C debuginfo=0 --emit=obj \
  --extern "graft_abi=$REL/libgraft_abi.rlib" \
  "$ROOT/crates/graft-mock-host/src/lib.rs" -o "$OUT/graft_mock_host.obj"
if objdump -t "$OUT/graft_mock_host.obj" | grep -q 'UND'; then
  echo "unexpected undefined symbols in mock host object:"
  objdump -t "$OUT/graft_mock_host.obj" | grep 'UND' | head
  die "mock host object is not self-contained"
fi
"$LLD" -flavor link /nologo /entry:mainCRTStartup /subsystem:console /nodefaultlib \
  /dynamicbase /opt:ref /map:"$OUT/baseline.map" /out:"$OUT/baseline.exe" \
  "$OUT/baseline_main.obj" "$OUT/graft_mock_host.obj"
[[ -s "$OUT/baseline.exe" ]] || die "baseline.exe was not produced"
pass "baseline.exe: $(stat -c%s "$OUT/baseline.exe") bytes; map written"

for s in graft_current_player graft_player_info graft_key_register graft_debug_overlay_line graft_chat_send graft_host_call; do
  va="$(sym_va "$s")" || die "baseline map missing $s"
  pass "$s @ 0x$va"
done

banner "Compile Graft mod via --api-lib-dir, pack, apply, verify"
"$H" build --baseline "$OUT/baseline.exe" --map "$OUT/baseline.map" \
  --mod "$ROOT/templates/graft-demo" --api-lib-dir "$REL" \
  --out "$OUT/graft-demo.hpatch" --apply-out "$OUT/baseline-graft.exe" --verify \
  --obj-dir "$OUT/obj" > "$OUT/build.log"
grep -q 'hook site "client.tick.pre" -> graft_demo_on_tick' "$OUT/build.log" || die "hook missing"
grep -q 'verify .*baseline-graft.exe: OK' "$OUT/build.log" || die "verify failed"
pass "graft-demo.hpatch built, applied, verify OK"
python3 "$ROOT/scripts/verify_moded.py" "$OUT/baseline-graft.exe" "$OUT/graft-demo.hpatch" > "$OUT/pyverify.log"
pass "independent verifier: $(tail -n1 "$OUT/pyverify.log")"

banner "Merge two independently built .hpatch files"
POST_DIR="$OUT/mod-post"
mkdir -p "$POST_DIR/src"
cat > "$POST_DIR/relink.mod.toml" <<'EOF'
id = "post_test"
name = "Post Test"
version = "0.1.0"

[[export]]
symbol = "post_test_on_tick"

[[hook]]
site = "client.tick.post"
symbol = "post_test_on_tick"
EOF
cat > "$POST_DIR/src/lib.rs" <<'EOF'
#![no_std]

unsafe extern "C" {
    fn relink_site_log(ptr: *const u8, len: usize);
}

const MESSAGE: &[u8] = b"post";

#[unsafe(no_mangle)]
pub extern "C" fn post_test_on_tick() -> u32 {
    unsafe { relink_site_log(MESSAGE.as_ptr(), MESSAGE.len()) };
    11
}
EOF
"$H" build --baseline "$OUT/baseline.exe" --map "$OUT/baseline.map" \
  --mod "$POST_DIR" --out "$OUT/post-test.hpatch" --obj-dir "$OUT/obj-post" \
  > "$OUT/post-build.log"

PRE_DIR="$OUT/mod-pre-second"
rm -rf "$PRE_DIR"
cp -r "$POST_DIR" "$PRE_DIR"
python3 - "$PRE_DIR/relink.mod.toml" "$PRE_DIR/src/lib.rs" <<'PY'
import sys
manifest, source = sys.argv[1:]
m = open(manifest).read()
m = m.replace('id = "post_test"', 'id = "pre_second_test"')
m = m.replace('name = "Post Test"', 'name = "Pre Second Test"')
m = m.replace('post_test_on_tick', 'pre_second_test_on_tick')
m = m.replace('site = "client.tick.post"', 'site = "client.tick.pre"')
open(manifest, "w").write(m)
s = open(source).read().replace('post_test_on_tick', 'pre_second_test_on_tick')
open(source, "w").write(s)
PY
"$H" build --baseline "$OUT/baseline.exe" --map "$OUT/baseline.map" \
  --mod "$PRE_DIR" --out "$OUT/pre-second-test.hpatch" --obj-dir "$OUT/obj-pre-second" \
  > "$OUT/pre-second-build.log"

"$H" merge --baseline "$OUT/baseline.exe" \
  --patch "$OUT/graft-demo.hpatch" --patch "$OUT/post-test.hpatch" \
  --patch "$OUT/pre-second-test.hpatch" \
  --out "$OUT/merged.hpatch" --apply-out "$OUT/baseline-merged.exe" --verify \
  > "$OUT/merge.log"
grep -q 'slots ok 2/2' "$OUT/merge.log" || die "merged patch did not verify both slots"
python3 - "$OUT/merged.hpatch" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
pre = [x for x in p["patches"] if x["site"] == "client.tick.pre"][0]
assert pre.get("new_flags_value"), pre
assert b"GRAFTSUB" in bytes.fromhex(p["new_section"]["bytes_hex"])
PY
pass "three linkable patches merged; two same-site subscribers use a dispatch table"

if command -v objdump >/dev/null 2>&1; then
  objdump -d -M intel --section=.relink "$OUT/baseline-graft.exe" > "$OUT/graft.dis"
  for s in graft_debug_overlay_line graft_chat_send graft_current_player graft_key_register graft_player_info graft_host_call; do
    va="$(sym_va "$s")"
    grep -q "call.*$va" "$OUT/graft.dis" || die "mod code does not call $s (0x$va)"
  done
  pass "objdump: mod calls graft_debug_overlay_line / graft_chat_send / graft_current_player / graft_key_register / graft_player_info / graft_host_call"
fi

echo
echo "All Graft API self-test steps passed."
echo "Artifacts under: $OUT"
echo "  baseline.exe / baseline-graft.exe / graft-demo.hpatch / graft_demo.obj"