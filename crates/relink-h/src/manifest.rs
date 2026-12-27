//! Mod manifests: Relink-H's `relink.mod.toml` plus a read-only fallback for the official
//! `horizon-mod.toml` (so a standard Horizon mod can be recognized, even if v0 cannot hook it).

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct ModManifest {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// `client`, `server` or `both` (default).
    #[serde(default)]
    pub side: Option<String>,
    /// Official Horizon mod API version this mod expects (e.g. "0.2"), if any.
    #[serde(default)]
    pub api: Option<String>,
    #[serde(default)]
    pub require: Vec<RequireDecl>,
    #[serde(default)]
    pub conflict: Vec<ConflictDecl>,
    #[serde(default)]
    pub export: Vec<ExportDecl>,
    #[serde(default)]
    pub hook: Vec<HookDecl>,
    #[serde(default)]
    pub order: OrderDecl,
    #[serde(skip)]
    pub dir: PathBuf,
    /// True when this manifest came from `horizon-mod.toml` only (official mod, no relink tables).
    #[serde(skip)]
    pub official_only: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RequireDecl {
    pub id: String,
    /// Version constraint; default `*`.
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ConflictDecl {
    pub id: String,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ExportDecl {
    /// Linker symbol name (`#[unsafe(no_mangle)] pub extern "C" fn ...`).
    pub symbol: String,
    /// Optional human-readable signature note (documentation only).
    #[serde(default)]
    pub signature: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HookDecl {
    /// Site id declared in the baseline (`relink_site::define_site!`).
    pub site: String,
    /// Exported symbol in this mod called when the site fires. Defaults to the site's
    /// `id`-derived name only if an export with the same name exists; spelled out normally.
    #[serde(default)]
    pub symbol: String,
    /// Lower runs first among subscribers of the same site.
    #[serde(default)]
    pub priority: i32,
    /// Same-site dispatch policy. `all` calls every subscriber; `first_handled` stops at the
    /// first non-zero `u32` result and otherwise calls the baseline default. When omitted,
    /// multi-subscriber sites use `all` unless a subscriber explicitly requests
    /// `first_handled`.
    #[serde(default)]
    pub dispatch: Option<String>,
    #[serde(default)]
    pub before: Vec<String>,
    #[serde(default)]
    pub after: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct OrderDecl {
    #[serde(default)]
    pub before: Vec<String>,
    #[serde(default)]
    pub after: Vec<String>,
}

/// A manifest as loaded from disk, with the resolved path of the mod directory.
#[derive(Debug, Clone)]
pub struct LoadedManifest {
    pub manifest: ModManifest,
    pub source_file: PathBuf,
}

#[derive(Debug)]
pub enum ManifestError {
    Io(PathBuf, std::io::Error),
    Parse(PathBuf, String),
    Invalid(PathBuf, Vec<String>),
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ManifestError::Io(p, e) => write!(f, "cannot read {}: {e}", p.display()),
            ManifestError::Parse(p, e) => write!(f, "cannot parse {}: {e}", p.display()),
            ManifestError::Invalid(p, errs) => {
                write!(f, "invalid manifest {}:", p.display())?;
                for e in errs {
                    write!(f, "\n  - {e}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ManifestError {}

/// Official `horizon-mod.toml` subset we recognize.
#[derive(Debug, Clone, Deserialize, Default)]
struct HorizonModToml {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    side: Option<String>,
    #[serde(default)]
    api: Option<String>,
    #[serde(default)]
    description: String,
}

impl ModManifest {
    /// Loads `relink.mod.toml` from `dir`. Falls back to `horizon-mod.toml` (official-only mod).
    pub fn load_dir(dir: &Path) -> Result<LoadedManifest, ManifestError> {
        let relink_path = dir.join("relink.mod.toml");
        let horizon_path = dir.join("horizon-mod.toml");

        if relink_path.is_file() {
            let text = fs::read_to_string(&relink_path)
                .map_err(|e| ManifestError::Io(relink_path.clone(), e))?;
            let mut m: ModManifest = toml::from_str(&text)
                .map_err(|e| ManifestError::Parse(relink_path.clone(), e.to_string()))?;
            // Fill blanks from horizon-mod.toml when present (single source of truth for id/version).
            if horizon_path.is_file() {
                if let Ok(h) = fs::read_to_string(&horizon_path)
                    .map_err(|e| ManifestError::Io(horizon_path.clone(), e))
                    .and_then(|t| {
                        toml::from_str::<HorizonModToml>(&t)
                            .map_err(|e| ManifestError::Parse(horizon_path.clone(), e.to_string()))
                    })
                {
                    if m.id.is_empty() {
                        m.id = h.id;
                    }
                    if m.name.is_empty() {
                        m.name = h.name;
                    }
                    if m.version.is_empty() {
                        m.version = h.version;
                    }
                    if m.side.is_none() {
                        m.side = h.side;
                    }
                    if m.api.is_none() {
                        m.api = h.api;
                    }
                }
            }
            m.dir = dir.to_path_buf();
            m.official_only = false;
            let errs = m.validate();
            if !errs.is_empty() {
                return Err(ManifestError::Invalid(relink_path, errs));
            }
            return Ok(LoadedManifest {
                manifest: m,
                source_file: relink_path,
            });
        }

        if horizon_path.is_file() {
            let text = fs::read_to_string(&horizon_path)
                .map_err(|e| ManifestError::Io(horizon_path.clone(), e))?;
            let h: HorizonModToml = toml::from_str(&text)
                .map_err(|e| ManifestError::Parse(horizon_path.clone(), e.to_string()))?;
            let m = ModManifest {
                id: h.id,
                name: h.name,
                version: h.version,
                description: h.description,
                side: h.side,
                api: h.api,
                dir: dir.to_path_buf(),
                official_only: true,
                ..Default::default()
            };
            let errs = m.validate();
            if !errs.is_empty() {
                return Err(ManifestError::Invalid(horizon_path, errs));
            }
            return Ok(LoadedManifest {
                manifest: m,
                source_file: horizon_path,
            });
        }

        Err(ManifestError::Io(
            relink_path,
            std::io::Error::new(std::io::ErrorKind::NotFound, "no relink.mod.toml or horizon-mod.toml"),
        ))
    }

    pub fn validate(&self) -> Vec<String> {
        let mut errs = Vec::new();
        if self.id.is_empty() {
            errs.push("`id` is required".into());
        } else if !self
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            errs.push(format!(
                "`id` {:?} may only contain ASCII letters, digits, `_` and `-`",
                self.id
            ));
        }
        if self.version.is_empty() {
            errs.push("`version` is required".into());
        } else if self.version.parse::<crate::version::Version>().is_err() {
            errs.push(format!("`version` {:?} is not a valid x.y.z version", self.version));
        }
        if let Some(side) = &self.side {
            if !matches!(side.as_str(), "client" | "server" | "both") {
                errs.push(format!("`side` must be client, server or both (got {side:?})"));
            }
        }
        let mut seen_export = std::collections::BTreeSet::new();
        for e in &self.export {
            if e.symbol.is_empty() {
                errs.push("an `[[export]]` has an empty `symbol`".into());
            }
            if !seen_export.insert(e.symbol.clone()) {
                errs.push(format!("duplicate export symbol {:?}", e.symbol));
            }
        }
        let mut seen_hook = std::collections::BTreeSet::new();
        for h in &self.hook {
            if h.site.is_empty() {
                errs.push("a `[[hook]]` has an empty `site`".into());
            } else if h.site.len() > 31 || !h.site.is_ascii() {
                errs.push(format!(
                    "hook site {:?} must be ASCII and at most 31 bytes",
                    h.site
                ));
            }
            if let Some(policy) = &h.dispatch {
                if policy != "all" && policy != "first_handled" {
                    errs.push(format!(
                        "hook for site {:?} has unsupported dispatch policy {:?} (expected \"all\" or \"first_handled\")",
                        h.site, policy
                    ));
                }
            }
            if h.symbol.is_empty() {
                errs.push(format!("hook for site {:?} has an empty `symbol`", h.site));
            } else if !seen_export.contains(&h.symbol) {
                errs.push(format!(
                    "hook for site {:?} names symbol {:?}, which is not declared in [[export]]",
                    h.site, h.symbol
                ));
            }
            if !seen_hook.insert(h.site.clone()) {
                errs.push(format!("duplicate hook for site {:?}", h.site));
            }
        }
        for r in &self.require {
            if r.id.is_empty() {
                errs.push("a `[[require]]` has an empty `id`".into());
            }
            if let Some(v) = &r.version {
                if let Err(e) = v.parse::<crate::version::Constraint>() {
                    errs.push(format!("require {:?}: bad version constraint {v:?}: {e}", r.id));
                }
            }
            if r.id == self.id {
                errs.push(format!("mod {:?} requires itself", self.id));
            }
        }
        for c in &self.conflict {
            if let Some(v) = &c.version {
                if let Err(e) = v.parse::<crate::version::Constraint>() {
                    errs.push(format!("conflict {:?}: bad version constraint {v:?}: {e}", c.id));
                }
            }
        }
        for id in self.order.before.iter().chain(self.order.after.iter()) {
            if id == &self.id {
                errs.push(format!("mod {:?} orders itself before/after itself", self.id));
            }
        }
        errs
    }

    /// All symbols this mod promises to define in its object file.
    pub fn exported_symbols(&self) -> Vec<String> {
        self.export.iter().map(|e| e.symbol.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmpdir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "relink_h_manifest_test_{}_{}",
            tag,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn parses_full_manifest() {
        let dir = tmpdir("full");
        let mut f = fs::File::create(dir.join("relink.mod.toml")).unwrap();
        writeln!(
            f,
            r#"
id = "hello"
name = "Hello"
version = "0.1.0"
side = "client"

[[require]]
id = "bar"
version = "^1.2"

[[conflict]]
id = "baz"
version = "<2.0.0"

[[export]]
symbol = "hello_on_tick"
signature = "extern \"C\" fn() -> u32"

[[hook]]
site = "client.tick.pre"
symbol = "hello_on_tick"
priority = 5

[order]
after = ["bar"]
"#
        )
        .unwrap();
        let loaded = ModManifest::load_dir(&dir).unwrap();
        let m = &loaded.manifest;
        assert_eq!(m.id, "hello");
        assert_eq!(m.require[0].id, "bar");
        assert_eq!(m.export[0].symbol, "hello_on_tick");
        assert_eq!(m.hook[0].site, "client.tick.pre");
        assert_eq!(m.order.after, vec!["bar".to_string()]);
        assert!(!m.official_only);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_hook_without_export() {
        let dir = tmpdir("bad");
        fs::write(
            dir.join("relink.mod.toml"),
            r#"
id = "bad"
version = "0.1.0"
[[hook]]
site = "s"
symbol = "missing"
"#,
        )
        .unwrap();
        let err = ModManifest::load_dir(&dir).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("not declared in [[export]]"), "{msg}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn falls_back_to_official_manifest() {
        let dir = tmpdir("official");
        fs::write(
            dir.join("horizon-mod.toml"),
            r#"
id = "sounds"
name = "Sounds"
version = "2.6.0"
api = "0.2"
side = "client"
capabilities = ["registries"]
"#,
        )
        .unwrap();
        let loaded = ModManifest::load_dir(&dir).unwrap();
        assert_eq!(loaded.manifest.id, "sounds");
        assert!(loaded.manifest.official_only);
        assert!(loaded.manifest.hook.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }
}