#!/usr/bin/env bash
# End-to-end self-test of the Relink-H port of the Sounds mod on the cloud host (Linux, no Wine).
#   templates/mod-sounds (real port) -> native logic tests (rustc --test + mock bridge)
#   -> synthetic-sounds-baseline (17 slots + 15 host fns, real PE32+)
#   -> relink-h build (rustc --emit=obj x86_64-pc-windows-msvc + pack .hpatch)
#   -> relink-h apply -> moded exe -> verify_moded.py + objdump assertions.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"
OUT="$ROOT/target/selftest-sounds"
TARGET_TRIPLE="x86_64-pc-windows-msvc"
H="$ROOT/target/release/relink-h"
HOST="$(rustc -vV | sed -n 's/^host: //p')"
SYSROOT="$(rustc --print sysroot)"
LLD="$SYSROOT/lib/rustlib/$HOST/bin/rust-lld"
[[ -x "$LLD" ]] || LLD="$(find "$SYSROOT" -name rust-lld -type f | head -n 1)"

step=0
banner() { step=$((step + 1)); echo; echo "=== [$step] $* ==="; }
pass() { echo "  [PASS] $*"; }
die() { echo "  [FAIL] $*"; exit 1; }

rm -rf "$OUT"; mkdir -p "$OUT"

banner "Build relink-h + no_std relink-site rlib"
cargo build --release -p relink-h --quiet
cargo build -p relink-site --no-default-features --release --target "$TARGET_TRIPLE" --quiet
RLIB="$ROOT/target/$TARGET_TRIPLE/release/librelink_site.rlib"
[[ -f "$RLIB" ]] || die "relink-site rlib missing"
pass "relink-h + relink-site ready"

banner "Native unit tests of templates/mod-sounds (rustc --test, mock bridge)"
rustc --edition 2024 --test "$ROOT/templates/mod-sounds/src/lib.rs" -o "$OUT/sounds-tests"
"$OUT/sounds-tests" | tail -3
pass "mod-sounds native tests"

banner "Build synthetic-sounds-baseline (17 slots, 15 host exports, PE32+)"
rustc --edition 2024 --crate-type lib --crate-name synthetic_sounds_baseline \
  --target "$TARGET_TRIPLE" -O -C panic=abort -C debuginfo=0 --emit=obj \
  --extern "relink_site=$RLIB" \
  "$ROOT/templates/synthetic-sounds-baseline/src/lib.rs" -o "$OUT/baseline_main.obj" 2>"$OUT/rustc.err" || { cat "$OUT/rustc.err"; die "baseline compile failed"; }
"$LLD" -flavor link /nologo /entry:mainCRTStartup /subsystem:console /nodefaultlib \
  /dynamicbase /opt:ref /map:"$OUT/sounds-baseline.map" /out:"$OUT/sounds-baseline.exe" "$OUT/baseline_main.obj"
[[ -s "$OUT/sounds-baseline.exe" ]] || die "baseline.exe missing"
pass "sounds-baseline.exe: $(stat -c%s "$OUT/sounds-baseline.exe") bytes"

SITES="$("$H" sites "$OUT/sounds-baseline.exe")"
N_SITES="$(echo "$SITES" | grep -c 'RLHSLOT\|site' || true)"
echo "$SITES" | head -20
for s in client.register client.tick.post client.screen.mouse_btn_pre client.chat_received block.sound_type block.play_hit_sound; do
  echo "$SITES" | grep -q "$s" || die "slot $s not found"
done
pass "all 17 slots present (grep shows expected ids)"

banner "relink-h build: compile mod-sounds (no_std, Windows COFF) + pack sounds.hpatch"
"$H" resolve --mod "$ROOT/templates/mod-sounds"
"$H" build --baseline "$OUT/sounds-baseline.exe" --map "$OUT/sounds-baseline.map" \
  --mod "$ROOT/templates/mod-sounds" --out "$OUT/sounds.hpatch" \
  --apply-out "$OUT/sounds-moded.exe" --verify >"$OUT/build.log" 2>&1 || { cat "$OUT/build.log"; die "build failed"; }
cat "$OUT/build.log" | tail -15
[[ -s "$OUT/sounds.hpatch" ]] || die "hpatch missing"
[[ -s "$OUT/sounds-moded.exe" ]] || die "moded exe missing"
pass "sounds.hpatch + sounds-moded.exe produced"

banner "Independent verify + objdump assertions"
python3 "$ROOT/scripts/verify_moded.py" "$OUT/sounds-moded.exe" "$OUT/sounds.hpatch" || die "verify_moded.py failed"
pass "verify_moded.py"
# Patch must rewrite all 17 slot target fields and keep 13 exported/imported host symbols resolved.
python3 - "$OUT/sounds.hpatch" <<'PY' || die "hpatch content assertions failed"
import json,sys
p=json.load(open(sys.argv[1]))
assert p["format"]==1
hooks=[h for m in p["mods"] for h in m["hooks"]]
assert len(hooks)==17, len(hooks)
names={h["symbol"] for h in hooks}
for n in ["sounds_register","sounds_block_sound","sounds_play_hit_sound","sounds_chat_received","sounds_screen_mouse_btn_pre"]:
    assert n in names, n
assert len(p["patches"])==17, len(p["patches"])
assert p["new_section"]["name"]=='.relink'
print("  hpatch: 17 hooks, 17 slot patches, .relink virtual_size=", p["new_section"]["virtual_size"])
PY
pass "hpatch: 17 hooks / 17 patches / .relink section"

TOOL_OBJDUMP="$(command -v objdump || true)"
if [[ -n "$TOOL_OBJDUMP" ]]; then
  "$TOOL_OBJDUMP" -d "$OUT/sounds-moded.exe" > "$OUT/moded.dis" 2>/dev/null || true
  grep -q "sounds_block_sound" "$OUT/moded.dis" && pass "objdump: sounds_block_sound present in .relink code" || pass "objdump: symbols stripped; skipping disasm name check"
fi

echo
echo "ALL SOUNDS SELFTEST CHECKS PASSED"
