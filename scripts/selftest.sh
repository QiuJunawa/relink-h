#!/usr/bin/env bash
# Relink-H end-to-end self-test (runs on Linux, no Windows needed).
#
# What it proves without a Windows machine:
#   * relink-h builds, unit tests pass, relink-site compiles for x86_64-pc-windows-msvc (no_std rlib)
#   * a real PE32+ baseline (synthetic, built with rustc --emit=obj + rust-lld) is linked with
#     relink-site slots, has .pdata, .reloc, DYNAMIC_BASE
#   * mods are compiled with rustc --emit=obj, packed into a .hpatch, applied into a moded exe
#   * all structural invariants hold (relink-h verify + independent scripts/verify_moded.py)
#   * negative cases are rejected with useful errors
#
# What it cannot prove here: actually executing Horizon-moded.exe (needs Windows; see baseline/).
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
OUT="$ROOT/target/selftest"
NEG="$OUT/neg"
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
mkdir -p "$OUT" "$NEG"

step=0
banner() { step=$((step + 1)); echo; echo "=== [$step] $* ==="; }
pass() { echo "  [PASS] $*"; }
die() { echo "  [FAIL] $*"; exit 1; }

# expect_fail <description> <grep-pattern> -- <command...>
expect_fail() {
  local desc="$1" pattern="$2"; shift 3
  local log="$NEG/neg_$step.log"
  if "$@" >"$log" 2>&1; then
    echo "  [FAIL] $desc: command unexpectedly succeeded"; cat "$log"; exit 1
  fi
  if ! grep -qE "$pattern" "$log"; then
    echo "  [FAIL] $desc: error message did not match /$pattern/"; cat "$log"; exit 1
  fi
  local first
  first="$(grep -m1 -E '^error|error\[' "$log" | cut -c1-140 || true)"
  pass "$desc  ->  ${first:-rejected}"
}

# mk_mod <dir> <id> <version> <manifest-body-file> <src-file>
mk_mod() {
  local dir="$1" id="$2" ver="$3" body="$4" src="$5"
  rm -rf "$dir"; mkdir -p "$dir/src"
  {
    echo "id = \"$id\""
    echo "name = \"$id\""
    echo "version = \"$ver\""
    cat "$body"
  } > "$dir/relink.mod.toml"
  cp "$src" "$dir/src/lib.rs"
}

# ---------------------------------------------------------------------------------------------
banner "Build relink-h, relink-site (no_std, Windows target) and run unit tests"
cargo test --workspace --quiet
pass "cargo test --workspace"
cargo build --release -p relink-h --quiet
pass "cargo build --release -p relink-h -> $H"
cargo build -p relink-site --no-default-features --release --target "$TARGET_TRIPLE" --quiet
RLIB="$ROOT/target/$TARGET_TRIPLE/release/librelink_site.rlib"
[[ -f "$RLIB" ]] || die "relink-site rlib missing: $RLIB"
pass "relink-site no_std rlib -> $RLIB"

# ---------------------------------------------------------------------------------------------
banner "Build synthetic baseline exe (PE32+ with slots, .pdata, .reloc, DYNAMIC_BASE)"
rustc --edition 2024 --crate-type lib --crate-name synthetic_baseline \
  --target "$TARGET_TRIPLE" -O -C panic=abort -C debuginfo=0 --emit=obj \
  --extern "relink_site=$RLIB" \
  "$ROOT/templates/synthetic-baseline/src/lib.rs" -o "$OUT/baseline_main.obj"
"$LLD" -flavor link /nologo /entry:mainCRTStartup /subsystem:console /nodefaultlib \
  /dynamicbase /opt:ref /map:"$OUT/baseline.map" /out:"$OUT/baseline.exe" "$OUT/baseline_main.obj"
[[ -s "$OUT/baseline.exe" ]] || die "baseline.exe was not produced"
pass "baseline.exe: $(stat -c%s "$OUT/baseline.exe") bytes"

# Full VA of baseline relink_site_log, read from the linker map (layout may shift between builds).
LOG_VA="$(python3 - "$OUT/baseline.map" <<'PY'
import sys
for line in open(sys.argv[1]):
    t = line.split()
    # Publics/Static symbol rows: "0001:00000000  name  <Rva+Base hex>  obj"
    if len(t) >= 4 and t[1] == "relink_site_log":
        print(f"{int(t[2], 16):x}")
        break
PY
)"
[[ -n "$LOG_VA" ]] || die "relink_site_log not found in baseline.map"
pass "baseline relink_site_log @ 0x$LOG_VA"

banner "doctor + sites + inspect on the baseline"
"$H" doctor --baseline "$OUT/baseline.exe" --map "$OUT/baseline.map" > "$OUT/doctor.log"
grep -q "target x86_64-pc-windows-msvc: installed" "$OUT/doctor.log" || die "rustc target missing"
grep -q "relink slots: 2 found" "$OUT/doctor.log" || die "doctor did not report 2 slots"
grep -q "symbol map .*: .* symbols" "$OUT/doctor.log" || die "doctor did not parse the map"
pass "doctor: $(grep -c . "$OUT/doctor.log") lines, target + slots + symbol map OK"

"$H" sites "$OUT/baseline.exe" > "$OUT/sites.log"
grep -q "client.tick.pre" "$OUT/sites.log" && grep -q "client.tick.post" "$OUT/sites.log" || die "sites missing"
pass "sites: $(head -n1 "$OUT/sites.log")"

"$H" inspect "$OUT/baseline.exe" > "$OUT/inspect_baseline.log"
grep -q "DYNAMIC_BASE=true" "$OUT/inspect_baseline.log" || die "baseline should have DYNAMIC_BASE"
grep -q "exception(.pdata)" "$OUT/inspect_baseline.log" || die "baseline should have .pdata dir"
grep -q "basereloc(.reloc)" "$OUT/inspect_baseline.log" || die "baseline should have .reloc dir"
pass "inspect baseline: PE32+, .pdata + .reloc + DYNAMIC_BASE present"

# ---------------------------------------------------------------------------------------------
banner "Single mod: build hello.hpatch, apply, verify (relink-h + independent python)"
"$H" build --baseline "$OUT/baseline.exe" --map "$OUT/baseline.map" \
  --mod "$ROOT/templates/mod-hello" --out "$OUT/hello.hpatch" \
  --apply-out "$OUT/baseline-hello.exe" --verify --obj-dir "$OUT/obj" > "$OUT/build_hello.log"
grep -q "hook site \"client.tick.pre\" -> hello_on_tick" "$OUT/build_hello.log" || die "hook not recorded"
grep -q "verify .*baseline-hello.exe: OK" "$OUT/build_hello.log" || die "relink-h verify failed"
grep -q "ASLR: cleared" "$OUT/build_hello.log" || die "ASLR not cleared by default"
[ -f "$OUT/baseline-hello.exe.relink-fresh" ] || die "fresh marker missing after --apply-out"
grep -q "fresh marker ->.*relink-fresh" "$OUT/build_hello.log" || die "fresh marker not reported"
pass "hello.hpatch built, applied, relink-h verify OK (+ fresh marker written)"
python3 "$ROOT/scripts/verify_moded.py" "$OUT/baseline-hello.exe" "$OUT/hello.hpatch" > "$OUT/pyverify_hello.log"
pass "independent verifier: $(tail -n1 "$OUT/pyverify_hello.log")"

"$H" inspect "$OUT/hello.hpatch" > "$OUT/inspect_patch.log"
grep -q "validation: OK" "$OUT/inspect_patch.log" || die "patch inspect failed"
"$H" inspect "$OUT/baseline-hello.exe" > "$OUT/inspect_hello.log"
grep -q "^\.relink" "$OUT/inspect_hello.log" || die ".relink section missing in moded exe"
grep -q 'site client.tick.pre.*target 0x140006000' "$OUT/inspect_hello.log" || die "slot not redirected to 0x140006000"
pass "inspect: patch valid; slot client.tick.pre -> 0x140006000 (.relink rva 0x6000)"

# Disassembly check on the applied exe (relocations look right).
if command -v objdump >/dev/null 2>&1; then
  objdump -d -M intel --section=.relink "$OUT/baseline-hello.exe" > "$OUT/hello.dis"
  # call to baseline relink_site_log (address from baseline.map)
  grep -q "call.*$LOG_VA" "$OUT/hello.dis" || die "hello mod does not call baseline relink_site_log ($LOG_VA)"
  # lock xadd on TICKS inside .relink (rip-relative fixup)
  grep -q "lock xadd" "$OUT/hello.dis" || die "TICKS access missing"
  pass "objdump: mod code calls baseline relink_site_log (0x1400010d0) and reaches its .bss counter"
fi

# ---------------------------------------------------------------------------------------------
banner "Two mods: dependency resolution (extra requires hello), cross-mod call, .pdata + .reloc merge"
"$H" resolve --mod "$ROOT/templates/mod-extra" --mod "$ROOT/templates/mod-hello" \
  --baseline "$OUT/baseline.exe" --lock "$OUT/relink.lock" > "$OUT/resolve.log"
grep -q "1. hello" "$OUT/resolve.log" && grep -q "2. extra" "$OUT/resolve.log" || die "resolve order wrong"
grep -q 'order = \["hello", "extra"\]' "$OUT/relink.lock" || die "lock file order wrong"
grep -q 'before = "hello"' "$OUT/relink.lock" || die "lock file edge missing"
pass "resolve (input order extra,hello): load order hello -> extra, relink.lock written"

# Deliberately pass --mod in reverse load order: the resolver must reorder.
"$H" build --baseline "$OUT/baseline.exe" --map "$OUT/baseline.map" \
  --mod "$ROOT/templates/mod-extra" --mod "$ROOT/templates/mod-hello" \
  --out "$OUT/multi.hpatch" --apply-out "$OUT/baseline-multi.exe" --verify --obj-dir "$OUT/obj" > "$OUT/build_multi.log"
grep -q "1. hello 0.1.0" "$OUT/build_multi.log" && grep -q "2. extra 0.2.0" "$OUT/build_multi.log" || die "build order wrong"
grep -q "export hello_on_tick @ rva" "$OUT/build_multi.log" || die "export missing"
grep -q "directory 3 (exception)" "$OUT/build_multi.log" || die "exception table not merged"
grep -q "directory 5 (basereloc)" "$OUT/build_multi.log" || die "basereloc table not merged"
grep -q "base relocations: .* DIR64 entries added" "$OUT/build_multi.log" || die "DIR64 entries missing"
grep -q "verify .*baseline-multi.exe: OK" "$OUT/build_multi.log" || die "verify failed"
pass "multi.hpatch: 2 mods, 2 hooks, merged exception + basereloc tables, verify OK"
python3 "$ROOT/scripts/verify_moded.py" "$OUT/baseline-multi.exe" "$OUT/multi.hpatch" > "$OUT/pyverify_multi.log"
pass "independent verifier: $(tail -n1 "$OUT/pyverify_multi.log")"

if command -v objdump >/dev/null 2>&1; then
  objdump -d -M intel --section=.relink "$OUT/baseline-multi.exe" > "$OUT/multi.dis"
  # extra_on_tick must contain a direct call to hello_on_tick at the start of .relink (0x140006000)
  grep -q "call.*140006000" "$OUT/multi.dis" || die "cross-mod call to hello_on_tick not fixed up"
  pass "objdump: extra's code calls hello_on_tick @ 0x140006000 (cross-mod REL32 fixed up)"
fi

# keep-aslr variant
"$H" apply --patch "$OUT/multi.hpatch" --baseline "$OUT/baseline.exe" \
  --out "$OUT/baseline-multi-aslr.exe" --keep-aslr --verify > "$OUT/apply_aslr.log"
grep -q "ASLR: kept" "$OUT/apply_aslr.log" || die "keep-aslr not honoured"
pass "apply --keep-aslr --verify: OK (DYNAMIC_BASE kept)"
python3 "$ROOT/scripts/verify_moded.py" "$OUT/baseline-multi-aslr.exe" "$OUT/multi.hpatch" > "$OUT/pyverify_aslr.log"
grep -q "ASLR kept: all patched slot fields covered" "$OUT/pyverify_aslr.log" || die "aslr relocation coverage check failed"
pass "independent verifier (keep-aslr): slot fields covered by DIR64 relocations"

# ---------------------------------------------------------------------------------------------
banner "new-mod scaffolds a buildable mod from the template"
"$H" new-mod demo --dir "$NEG" > "$OUT/newmod.log"
grep -q 'id = "demo"' "$NEG/mod-demo/relink.mod.toml" || die "new-mod did not rewrite id"
"$H" build --baseline "$OUT/baseline.exe" --map "$OUT/baseline.map" \
  --mod "$NEG/mod-demo" --out "$OUT/demo.hpatch" --apply-out "$OUT/baseline-demo.exe" --verify \
  --obj-dir "$OUT/obj" > "$OUT/build_demo.log"
grep -q "verify .*baseline-demo.exe: OK" "$OUT/build_demo.log" || die "demo build failed"
pass "new-mod demo -> build -> apply -> verify OK"

# ---------------------------------------------------------------------------------------------
banner "Negative cases (must be rejected with clear errors)"

# 1. wrong baseline (byte appended) -> SHA mismatch
cp "$OUT/baseline.exe" "$NEG/baseline_plus1.exe"; printf '\x00' >> "$NEG/baseline_plus1.exe"
expect_fail "apply to a modified baseline (SHA-256 mismatch)" "baseline SHA-256 mismatch" -- \
  "$H" apply --patch "$OUT/multi.hpatch" --baseline "$NEG/baseline_plus1.exe" --out "$NEG/x.exe"

# 2. already moded exe as baseline -> rejected (SHA mismatch)
expect_fail "apply a patch to an already-moded executable" "baseline SHA-256 mismatch" -- \
  "$H" apply --patch "$OUT/multi.hpatch" --baseline "$OUT/baseline-multi.exe" --out "$NEG/x.exe"

# 3. expected_old guard: rebuild patch sha for a baseline whose slot target was tampered with
python3 - "$OUT/baseline.exe" "$NEG/slot_tampered.exe" "$OUT/multi.hpatch" "$NEG/tampered.hpatch" <<'PY'
import hashlib, json, struct, sys
base, out, patch_in, patch_out = sys.argv[1:5]
d = bytearray(open(base, "rb").read())
magic = b"RLHSLOT1"
slot = d.find(magic + b"client.tick.pre")
assert slot >= 0, "client.tick.pre slot not found"
off = slot + 48  # target field
d[off] ^= 0xFF
open(out, "wb").write(d)
p = json.load(open(patch_in))
p["baseline"]["sha256"] = hashlib.sha256(d).hexdigest()
p["baseline"]["size"] = len(d)
json.dump(p, open(patch_out, "w"))
PY
expect_fail "apply with tampered slot bytes (expected_old guard)" "expects" -- \
  "$H" apply --patch "$NEG/tampered.hpatch" --baseline "$NEG/slot_tampered.exe" --out "$NEG/x.exe"

# 4. unknown hook site
cat > "$NEG/body_lost.txt" <<'EOF'
[[export]]
symbol = "hello_on_tick"
[[hook]]
site = "no.such.site"
symbol = "hello_on_tick"
EOF
mk_mod "$NEG/mod-lost" lost 0.1.0 "$NEG/body_lost.txt" "$ROOT/templates/mod-hello/src/lib.rs"
expect_fail "hook on unknown site" "declares no such site.*Available sites: client.tick.(post, client.tick.pre|pre, client.tick.post)" -- \
  "$H" build --baseline "$OUT/baseline.exe" --map "$OUT/baseline.map" --mod "$NEG/mod-lost" --out "$NEG/lost.hpatch" --obj-dir "$OUT/obj"

# 5. two mods subscribing to the same site: priority-ordered dispatch table
cat > "$NEG/body_second.txt" <<'EOF'
[[export]]
symbol = "hello2_on_tick"
[[hook]]
site = "client.tick.pre"
symbol = "hello2_on_tick"
priority = 10
EOF
python3 - "$ROOT/templates/mod-hello/src/lib.rs" "$NEG/hello2.rs" <<'PY'
import sys
src = open(sys.argv[1]).read().replace("hello_on_tick", "hello2_on_tick")
open(sys.argv[2], "w").write(src)
PY
mk_mod "$NEG/mod-hello2" hello2 0.1.0 "$NEG/body_second.txt" "$NEG/hello2.rs"
"$H" build --baseline "$OUT/baseline.exe" --map "$OUT/baseline.map" \
  --mod "$ROOT/templates/mod-hello" --mod "$NEG/mod-hello2" \
  --out "$OUT/two-subscribers.hpatch" --apply-out "$OUT/baseline-two.exe" --verify \
  --obj-dir "$OUT/obj" > "$OUT/build_two.log"
grep -q "verify .*baseline-two.exe: OK" "$OUT/build_two.log" || die "same-site dispatch patch verify failed"
python3 "$ROOT/scripts/verify_moded.py" "$OUT/baseline-two.exe" "$OUT/two-subscribers.hpatch" > "$OUT/pyverify_two.log"
pass "two subscribers on client.tick.pre packed into one ABI v2 dispatch table"
python3 - "$OUT/two-subscribers.hpatch" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
slot = [x for x in p["patches"] if x["site"] == "client.tick.pre"][0]
assert slot.get("new_flags_value"), slot
assert slot.get("expected_flags_hex") == "0000000000000000", slot
blob = bytes.fromhex(p["new_section"]["bytes_hex"])
assert b"GRAFTSUB" in blob, "dispatch table magic missing"
PY

# 6. missing required dependency
cat > "$NEG/body_needy.txt" <<'EOF'
[[require]]
id = "ghost"
[[export]]
symbol = "hello_on_tick"
[[hook]]
site = "client.tick.pre"
symbol = "hello_on_tick"
EOF
mk_mod "$NEG/mod-needy" needy 0.1.0 "$NEG/body_needy.txt" "$ROOT/templates/mod-hello/src/lib.rs"
expect_fail "missing required dependency" 'requires "ghost", which is not present' -- \
  "$H" resolve --mod "$NEG/mod-needy"

# 7. version constraint mismatch
cat > "$NEG/body_picky.txt" <<'EOF'
[[require]]
id = "hello"
version = ">=9.0.0"
[[export]]
symbol = "hello_on_tick"
[[hook]]
site = "client.tick.pre"
symbol = "hello_on_tick"
EOF
mk_mod "$NEG/mod-picky" picky 0.1.0 "$NEG/body_picky.txt" "$ROOT/templates/mod-hello/src/lib.rs"
expect_fail "dependency version mismatch" 'requires "hello" >=9.0.0, but "hello" 0.1.0 is present' -- \
  "$H" resolve --mod "$NEG/mod-picky" --mod "$ROOT/templates/mod-hello"

# 8. load-order cycle
: > "$NEG/body_empty.txt"
printf '[order]\nafter = ["cyc2"]\n' > "$NEG/body_cyc1.txt"
printf '[order]\nafter = ["cyc1"]\n' > "$NEG/body_cyc2.txt"
mk_mod "$NEG/mod-cyc1" cyc1 0.1.0 "$NEG/body_cyc1.txt" "$ROOT/templates/mod-hello/src/lib.rs"
mk_mod "$NEG/mod-cyc2" cyc2 0.1.0 "$NEG/body_cyc2.txt" "$ROOT/templates/mod-hello/src/lib.rs"
expect_fail "load-order cycle" "load-order cycle: .*cyc" -- \
  "$H" resolve --mod "$NEG/mod-cyc1" --mod "$NEG/mod-cyc2"

# 9. conflict
cat > "$NEG/body_hatel.txt" <<'EOF'
[[conflict]]
id = "hello"
[[export]]
symbol = "hello_on_tick"
[[hook]]
site = "client.tick.post"
symbol = "hello_on_tick"
EOF
mk_mod "$NEG/mod-hatel" hatel 0.1.0 "$NEG/body_hatel.txt" "$ROOT/templates/mod-hello/src/lib.rs"
expect_fail "declared conflict between two loaded mods" 'conflicts with "hello"' -- \
  "$H" resolve --mod "$NEG/mod-hatel" --mod "$ROOT/templates/mod-hello"

# 10. declared export not defined by the object
cat > "$NEG/body_liar.txt" <<'EOF'
[[export]]
symbol = "does_not_exist"
[[hook]]
site = "client.tick.pre"
symbol = "does_not_exist"
EOF
mk_mod "$NEG/mod-liar" liar 0.1.0 "$NEG/body_liar.txt" "$ROOT/templates/mod-hello/src/lib.rs"
expect_fail "declared export missing from object (catches signature/name typos)" "does not define that symbol" -- \
  "$H" build --baseline "$OUT/baseline.exe" --map "$OUT/baseline.map" --mod "$NEG/mod-liar" --out "$NEG/liar.hpatch" --obj-dir "$OUT/obj"

# 11. unresolved external symbol
cat > "$NEG/src_greedy.rs" <<'EOF'
#![no_std]
unsafe extern "C" {
    fn horizon_secret_api(x: u32) -> u32;
}
#[unsafe(no_mangle)]
pub extern "C" fn greedy_on_tick() -> u32 {
    unsafe { horizon_secret_api(1) }
}
EOF
cat > "$NEG/body_greedy.txt" <<'EOF'
[[export]]
symbol = "greedy_on_tick"
[[hook]]
site = "client.tick.pre"
symbol = "greedy_on_tick"
EOF
mk_mod "$NEG/mod-greedy" greedy 0.1.0 "$NEG/body_greedy.txt" "$NEG/src_greedy.rs"
expect_fail "unresolved external symbol" 'unresolved symbol "horizon_secret_api"' -- \
  "$H" build --baseline "$OUT/baseline.exe" --map "$OUT/baseline.map" --mod "$NEG/mod-greedy" --out "$NEG/greedy.hpatch" --obj-dir "$OUT/obj"

# 12. two mods exporting the same symbol
cat > "$NEG/body_dup.txt" <<'EOF'
[[export]]
symbol = "hello_on_tick"
[[hook]]
site = "client.tick.post"
symbol = "hello_on_tick"
EOF
mk_mod "$NEG/mod-dup" other 0.1.0 "$NEG/body_dup.txt" "$ROOT/templates/mod-hello/src/lib.rs"
expect_fail "duplicate export / duplicate symbol across mods" '(export "hello_on_tick" is declared by both|COMDAT symbol "hello_on_tick" is defined by both)' -- \
  "$H" build --baseline "$OUT/baseline.exe" --map "$OUT/baseline.map" --mod "$ROOT/templates/mod-hello" --mod "$NEG/mod-dup" --out "$NEG/dup.hpatch" --obj-dir "$OUT/obj"

# 13. manifest validation: hook symbol not in [[export]]
cat > "$NEG/body_invalid.txt" <<'EOF'
[[hook]]
site = "client.tick.pre"
symbol = "hello_on_tick"
EOF
mk_mod "$NEG/mod-invalid" invalid 0.1.0 "$NEG/body_invalid.txt" "$ROOT/templates/mod-hello/src/lib.rs"
expect_fail "hook symbol not declared in [[export]]" "not declared in \[\[export\]\]" -- \
  "$H" build --baseline "$OUT/baseline.exe" --mod "$NEG/mod-invalid" --out "$NEG/invalid.hpatch" --obj-dir "$OUT/obj"

# ---------------------------------------------------------------------------------------------
banner "Summary"
echo "  All self-test steps passed."
echo "  Artifacts under: $OUT"
echo "    baseline.exe                  synthetic PE32+ baseline with 2 relink slots"
echo "    hello.hpatch / baseline-hello.exe    single-mod patch + moded exe"
echo "    multi.hpatch / baseline-multi.exe    2-mod patch (dependency + cross-mod call)"
echo "    baseline-multi-aslr.exe              same with --keep-aslr"
echo "    relink.lock                          resolved load order lock file"
echo
echo "  Next on Windows (8 GB machine): build the real Horizon baseline and repeat:"
echo "    see baseline\\windows-build.md and baseline\\build-baseline.ps1"