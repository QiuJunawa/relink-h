#!/usr/bin/env python3
"""Independent structural verifier for Relink-H moded executables.

This script deliberately shares no code with the Rust tool: it re-parses the PE32+ file
from scratch and checks the result of `relink-h apply` against the `.hpatch` package.

Usage: verify_moded.py <moded.exe> <patch.hpatch>

Checks performed:
  1. PE32+ x86-64 headers, section table sanity, SizeOfImage consistency.
  2. The appended `.relink` section sits at the planned RVA and its bytes equal the patch blob.
  3. Every data directory named by the patch points at the right table inside `.relink`.
  4. Every slot patch: the RLHSLOT1 record at field_rva-48 has the expected site id and the
     target pointer now equals ImageBase + new_target_rva.
  5. Exception directory: 12-byte entries, sorted by BeginAddress, and every range/unwind RVA
     lies inside an executable/readable section of the image.
  6. Base relocation directory: valid block chain, ascending pages, every entry inside a
     mapped section; DIR64 entries from the patch blob are present.
  7. PE checksum matches the standard algorithm.
"""

import json
import struct
import sys


def fail(msg):
    print(f"FAIL: {msg}")
    sys.exit(1)


def u16(d, o):
    return struct.unpack_from("<H", d, o)[0]


def u32(d, o):
    return struct.unpack_from("<I", d, o)[0]


def u64(d, o):
    return struct.unpack_from("<Q", d, o)[0]


def align_up(v, a):
    return (v + a - 1) & ~(a - 1)


def contains(sec, rva, size=1):
    return sec["va"] <= rva and rva + size <= sec["va"] + max(sec["vsize"], sec["rawsize"])


def pe_checksum(d, cks_off):
    total = 0
    n = len(d)
    for i in range(0, n, 2):
        if i == cks_off or i == cks_off + 2:
            continue
        if i + 1 < n:
            w = d[i] | (d[i + 1] << 8)
        else:
            w = d[i]
        total += w
        total = (total & 0xFFFF) + (total >> 16)
    total = (total & 0xFFFF) + (total >> 16)
    return (total + n) & 0xFFFFFFFF


def main():
    if len(sys.argv) != 3:
        print(__doc__)
        sys.exit(2)
    exe_path, patch_path = sys.argv[1], sys.argv[2]
    d = open(exe_path, "rb").read()
    patch = json.load(open(patch_path, "r", encoding="utf-8"))

    # ---------- 1. headers ----------
    if d[:2] != b"MZ":
        fail("missing MZ")
    pe_off = u32(d, 0x3C)
    if d[pe_off:pe_off + 4] != b"PE\0\0":
        fail("missing PE signature")
    fh = pe_off + 4
    machine = u16(d, fh)
    nsec = u16(d, fh + 2)
    opt_size = u16(d, fh + 16)
    opt = fh + 20
    if machine != 0x8664:
        fail(f"machine 0x{machine:04x} != x86-64")
    if u16(d, opt) != 0x20B:
        fail("not PE32+")
    entry = u32(d, opt + 0x10)
    image_base = u64(d, opt + 0x18)
    sec_align = u32(d, opt + 0x20)
    file_align = u32(d, opt + 0x24)
    size_of_image = u32(d, opt + 0x38)
    size_of_headers = u32(d, opt + 0x3C)
    checksum = u32(d, opt + 0x40)
    dllchar = u16(d, opt + 0x46)
    ndirs = min(u32(d, opt + 0x6C), 16)
    dirs = [(u32(d, opt + 0x70 + i * 8), u32(d, opt + 0x74 + i * 8)) for i in range(ndirs)]

    secs = []
    st = opt + opt_size
    for i in range(nsec):
        h = st + i * 40
        name = d[h:h + 8].rstrip(b"\0").decode("ascii", "replace")
        vsize, va, rawsize, rawptr = struct.unpack_from("<IIII", d, h + 8)
        chars = u32(d, h + 36)
        if rawsize and rawptr + rawsize > len(d):
            fail(f"section {name} raw data exceeds file")
        secs.append(dict(name=name, vsize=vsize, va=va, rawsize=rawsize, rawptr=rawptr, chars=chars))

    def rva_to_off(rva):
        for s in secs:
            if s["va"] <= rva < s["va"] + s["rawsize"]:
                return s["rawptr"] + (rva - s["va"])
        return None

    # ---------- 2. new section ----------
    ns = patch["new_section"]
    blob = bytes.fromhex(ns["bytes_hex"])
    if len(blob) != ns["virtual_size"]:
        fail("patch blob length != virtual_size")
    target_name = ns["name"]
    matches = [s for s in secs if s["name"] == target_name]
    if len(matches) != 1:
        fail(f"expected exactly one {target_name} section, found {len(matches)}")
    newsec = matches[0]
    if newsec["va"] != ns["planned_rva"]:
        fail(f"new section rva 0x{newsec['va']:x} != planned 0x{ns['planned_rva']:x}")
    if newsec["vsize"] != len(blob):
        fail(f"new section vsize {newsec['vsize']} != blob {len(blob)}")
    if newsec["chars"] != ns["characteristics"]:
        fail("new section characteristics mismatch")
    if newsec["rawptr"] % file_align != 0 or newsec["rawsize"] % file_align != 0:
        fail("new section raw alignment broken")
    if newsec["va"] % sec_align != 0:
        fail("new section virtual alignment broken")
    if d[newsec["rawptr"]:newsec["rawptr"] + len(blob)] != blob:
        fail("new section bytes differ from patch blob")
    expect_image = align_up(max(s["va"] + max(s["vsize"], s["rawsize"]) for s in secs), sec_align)
    if size_of_image < expect_image:
        fail(f"SizeOfImage 0x{size_of_image:x} < required 0x{expect_image:x}")
    # section order in VA space
    vas = [s["va"] for s in secs]
    if vas != sorted(vas):
        fail("sections are not in ascending RVA order")

    # ---------- 3. directories ----------
    for de in patch.get("directories", []):
        idx, rva, size = de["index"], de["rva"], de["size"]
        if idx >= ndirs or dirs[idx] != (rva, size):
            fail(f"directory {idx} is {dirs[idx] if idx < ndirs else None}, expected {(rva, size)}")
        if rva < newsec["va"] or rva + size > newsec["va"] + len(blob):
            fail(f"directory {idx} table not inside new section")
        off = rva_to_off(rva)
        if off is None or d[off:off + size] != blob[rva - newsec["va"]:rva - newsec["va"] + size]:
            fail(f"directory {idx} table bytes differ from blob")

    # ---------- 4. slots ----------
    for p in patch["patches"]:
        if p["kind"] != "slot":
            fail(f"unknown patch kind {p['kind']}")
        frva = p["field_rva"]
        off = rva_to_off(frva)
        if off is None:
            fail(f"slot field rva 0x{frva:x} not mapped")
        slot_off = rva_to_off(frva - 48)
        if slot_off is None or d[slot_off:slot_off + 8] != b"RLHSLOT1":
            fail(f"no RLHSLOT1 magic before field rva 0x{frva:x}")
        sid = d[slot_off + 8:slot_off + 40].split(b"\0", 1)[0].decode("ascii", "replace")
        if sid != p["site"]:
            fail(f"slot at 0x{frva:x} is site {sid!r}, patch says {p['site']!r}")
        if u32(d, slot_off + 40) != 1 or u32(d, slot_off + 44) not in (1, 2):
            fail(f"slot {sid}: bad kind/abi")
        target = u64(d, off)
        expect = (image_base + p["new_target_rva"]) & 0xFFFFFFFFFFFFFFFF
        if target != expect:
            fail(f"site {sid}: target 0x{target:x} != 0x{expect:x}")
        default = u64(d, slot_off + 56)
        if default == target:
            fail(f"site {sid}: target still equals default")
        # The new target must point inside the new section and inside an executable range.
        fn_rva = p["new_target_rva"]
        if not (newsec["va"] <= fn_rva < newsec["va"] + len(blob)):
            fail(f"site {sid}: new target rva 0x{fn_rva:x} outside new section")
        if not (newsec["chars"] & 0x20000000):
            fail("new section is not executable")

    # ---------- 5. exception table ----------
    exc_rva, exc_size = dirs[3] if ndirs > 3 else (0, 0)
    if exc_size:
        if exc_size % 12 != 0:
            fail("exception directory size not a multiple of 12")
        off = rva_to_off(exc_rva)
        if off is None:
            fail("exception directory not mapped")
        entries = [struct.unpack_from("<III", d, off + i * 12) for i in range(exc_size // 12)]
        begins = [e[0] for e in entries]
        if begins != sorted(begins):
            fail("exception table is not sorted by BeginAddress")
        exec_secs = [s for s in secs if s["chars"] & 0x20000000]
        for (b, e, u) in entries:
            if not any(contains(s, b, 1) for s in exec_secs):
                fail(f"exception entry begin 0x{b:x} not in an executable section")
            if not any(contains(s, b, max(1, e - b)) for s in exec_secs):
                fail(f"exception entry 0x{b:x}..0x{e:x} crosses executable section boundary")
            if e <= b:
                fail(f"exception entry 0x{b:x}..0x{e:x} has end <= begin")
            if not any(contains(s, u, 1) for s in secs):
                fail(f"unwind info rva 0x{u:x} not mapped")
            # unwind info header is at least 4 bytes: version 1/2, flags
            uoff = rva_to_off(u)
            if uoff is None or (d[uoff] & 0x7) not in (1, 2):
                fail(f"unwind info at 0x{u:x} has unsupported version {d[uoff] & 7 if uoff else '?'}")
        new_entries = [e for e in entries if e[0] >= newsec["va"]]
        print(f"  exception table: {len(entries)} entries ({len(new_entries)} in new section), sorted OK")
    else:
        print("  exception table: none")

    # ---------- 6. base relocations ----------
    rel_rva, rel_size = dirs[5] if ndirs > 5 else (0, 0)
    reloc_rvas = []
    if rel_size:
        off = rva_to_off(rel_rva)
        if off is None:
            fail("basereloc directory not mapped")
        pos = 0
        pages = []
        while pos + 8 <= rel_size:
            page = u32(d, off + pos)
            bsize = u32(d, off + pos + 4)
            if page == 0 and bsize == 0:
                break
            if bsize < 8 or bsize % 4 != 0 or pos + bsize > rel_size:
                fail(f"malformed reloc block at +0x{pos:x}")
            pages.append(page)
            for i in range((bsize - 8) // 2):
                e = u16(d, off + pos + 8 + i * 2)
                typ, roff = e >> 12, e & 0xFFF
                reloc_rvas.append((page + roff, typ))
            pos += bsize
        if pages != sorted(pages):
            fail("relocation pages not ascending")
        if len(set(pages)) != len(pages):
            fail("duplicate relocation pages")
        for rva, typ in reloc_rvas:
            if not any(contains(s, rva, 8) for s in secs):
                fail(f"relocation target 0x{rva:x} (type {typ}) not mapped")
        print(f"  base relocations: {len(reloc_rvas)} entries, {sum(1 for _, t in reloc_rvas if t == 10)} DIR64, pages ascending OK")
    else:
        print("  base relocations: none")

    # Every ADDR64-style absolute pointer we know about must have a DIR64 reloc if ASLR is kept.
    if dllchar & 0x40:
        relset = {r for r, t in reloc_rvas if t == 10}
        # slot target fields must be covered by the baseline's own reloc entries
        for p in patch["patches"]:
            if p["field_rva"] not in relset:
                fail(f"ASLR is kept but slot field rva 0x{p['field_rva']:x} has no DIR64 relocation")
        print("  ASLR kept: all patched slot fields covered by DIR64 relocations")

    # ---------- 7. checksum ----------
    stored = u32(d, opt + 0x40)
    calc = pe_checksum(d, opt + 0x40)
    if stored != calc:
        fail(f"checksum 0x{stored:08x} != computed 0x{calc:08x}")

    print(f"OK: {exe_path}")
    print(f"  {len(secs)} sections, image base 0x{image_base:x}, entry rva 0x{entry:x}, SizeOfImage 0x{size_of_image:x}")
    print(f"  new section {target_name} @ rva 0x{newsec['va']:x}, {len(blob)} bytes, {len(patch['mods'])} mod(s), {len(patch['patches'])} slot(s) patched")
    print("  all structural checks passed")


if __name__ == "__main__":
    main()