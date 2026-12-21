//! Baseline symbol maps: `name -> RVA`. Two sources are accepted:
//!
//! 1. Linker map files (MSVC `link.exe /MAP` and `lld-link /MAP`, same textual layout):
//!    ```text
//!     Preferred load address is 0000000140000000
//!      Address         Publics by Value              Rva+Base               Lib:Object
//!      0001:00000000       relink_site_log            0000000140001000     baseline.obj
//!     ```
//! 2. JSON: `{ "relink_site_log": 4096 }`, `{ "symbols": { ... } }`, or
//!    `[ { "name": "...", "rva": 4096 } ]`.
//!
//! The map's "Rva+Base" column includes the preferred load address, so it is converted to a
//! plain RVA by subtracting the preferred load address.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub type SymbolMap = BTreeMap<String, u64>;

pub fn load_symbols(path: &Path, image_base: u64, size_of_image: u32) -> Result<SymbolMap, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("cannot read symbol file {}: {e}", path.display()))?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let map = if ext == "json" {
        parse_json(&text).map_err(|e| format!("{}: {e}", path.display()))?
    } else {
        parse_map_text(&text, image_base, size_of_image).map_err(|e| format!("{}: {e}", path.display()))?
    };
    Ok(map)
}

/// Parses MSVC / lld-link map text. `default_base` is used when the file has no
/// "Preferred load address" line.
pub fn parse_map_text(text: &str, default_base: u64, size_of_image: u32) -> Result<SymbolMap, String> {
    let mut base = default_base;
    let mut out = SymbolMap::new();
    for (lineno, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(pos) = trimmed.find("Preferred load address is") {
            let hex = trimmed[pos + "Preferred load address is".len()..].trim();
            if let Ok(b) = u64::from_str_radix(hex, 16) {
                base = b;
            }
            continue;
        }
        let toks: Vec<&str> = trimmed.split_whitespace().collect();
        if toks.len() < 4 {
            continue;
        }
        // First token: "ssss:oooooooo" (section:offset).
        let Some((sec, off)) = toks[0].split_once(':') else {
            continue;
        };
        if sec.is_empty()
            || off.is_empty()
            || !sec.bytes().all(|b| b.is_ascii_hexdigit())
            || !off.bytes().all(|b| b.is_ascii_hexdigit())
        {
            continue;
        }
        let name = toks[1];
        // Names in map files are plain; reject obvious header columns.
        if name.eq_ignore_ascii_case("Size") || name.eq_ignore_ascii_case("Align") {
            continue;
        }
        let addr_tok = toks[2];
        let Ok(addr) = u64::from_str_radix(addr_tok, 16) else {
            continue;
        };
        if addr_tok.len() < 8 {
            return Err(format!("line {}: address column {addr_tok:?} too short", lineno + 1));
        }
        let rva = if addr >= base && base != 0 && addr - base < 1u64 << 32 {
            addr - base
        } else {
            addr
        };
        if rva >= size_of_image as u64 && size_of_image != 0 {
            continue; // belongs to something outside the image (should not happen)
        }
        out.insert(name.to_string(), rva);
    }
    Ok(out)
}

/// Parses the JSON symbol index forms described in the module docs.
pub fn parse_json(text: &str) -> Result<SymbolMap, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("invalid JSON: {e}"))?;
    let mut out = SymbolMap::new();
    let read_entry = |name: &str, val: &serde_json::Value, out: &mut SymbolMap| -> Result<(), String> {
        let rva = match val {
            serde_json::Value::Number(n) => n.as_u64().ok_or_else(|| format!("symbol {name:?}: RVA is not a non-negative integer"))?,
            serde_json::Value::Object(o) => o
                .get("rva")
                .and_then(|x| x.as_u64())
                .ok_or_else(|| format!("symbol {name:?}: object entry needs a numeric `rva`"))?,
            serde_json::Value::String(s) => {
                let t = s.trim();
                let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
                u64::from_str_radix(t, 16).map_err(|_| format!("symbol {name:?}: {s:?} is not a hex RVA"))?
            }
            _ => return Err(format!("symbol {name:?}: unsupported JSON value")),
        };
        out.insert(name.to_string(), rva);
        Ok(())
    };
    match v {
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::Object(syms)) = map.get("symbols") {
                for (k, val) in syms {
                    read_entry(k, val, &mut out)?;
                }
            } else {
                for (k, val) in map.iter() {
                    if k == "image_base" || k == "size_of_image" || k == "generator" || k == "baseline_sha256" {
                        continue;
                    }
                    read_entry(k, val, &mut out)?;
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for (i, item) in arr.iter().enumerate() {
                let o = item.as_object().ok_or_else(|| format!("symbols[{i}]: expected an object"))?;
                let name = o
                    .get("name")
                    .and_then(|x| x.as_str())
                    .ok_or_else(|| format!("symbols[{i}]: missing string `name`"))?;
                let val = o.get("rva").ok_or_else(|| format!("symbols[{i}]: missing `rva`"))?;
                read_entry(name, val, &mut out)?;
            }
        }
        _ => return Err("expected a JSON object or array".into()),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lld_link_map() {
        let text = "\n a2\n\n Timestamp is 6b27250c (Sun Dec 20 08:45:00 2026)\n\n Preferred load address is 0000000140000000\n\n Start         Length     Name                   Class\n 0001:00000000 00000004H .text                   CODE\n\n  Address         Publics by Value              Rva+Base               Lib:Object\n\n 0001:00000000       mainCRTStartup             0000000140001000     a.obj\n 0001:00000010       relink_site_log            0000000140001010     a.obj\n\n entry point at         0001:00000000\n\n Static symbols\n";
        let m = parse_map_text(text, 0, 0x10000).unwrap();
        assert_eq!(m.get("mainCRTStartup"), Some(&0x1000));
        assert_eq!(m.get("relink_site_log"), Some(&0x1010));
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn parses_msvc_map_without_base_line_subtracts_given_base() {
        let text = " 0001:00000000       foo   0000000140001234 f  a.obj\n";
        let m = parse_map_text(text, 0x1_4000_0000, 0x10000).unwrap();
        assert_eq!(m.get("foo"), Some(&0x1234));
    }

    #[test]
    fn parses_json_variants() {
        let a = parse_json(r#"{ "foo": 4096, "bar": "0x2000" }"#).unwrap();
        assert_eq!(a["foo"], 4096);
        assert_eq!(a["bar"], 0x2000);
        let b = parse_json(r#"{ "symbols": { "foo": { "rva": 4352 } } }"#).unwrap();
        assert_eq!(b["foo"], 0x1100);
        let c = parse_json(r#"[ { "name": "x", "rva": 16 } ]"#).unwrap();
        assert_eq!(c["x"], 16);
        let d = parse_json(r#"{ "image_base": 5, "foo": 7 }"#).unwrap();
        assert_eq!(d.len(), 1);
        assert!(parse_json("[]").unwrap().is_empty());
        assert!(parse_json("not json").is_err());
    }
}