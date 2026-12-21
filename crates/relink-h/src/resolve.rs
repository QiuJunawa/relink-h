//! Dependency / conflict / load-order resolution.
//!
//! Edges mean "must be loaded before":
//! - `A requires B`  → B → A (B loads first)
//! - `A: order.after = ["B"]` → B → A
//! - `A: order.before = ["B"]` → A → B
//!
//! Dependencies must exist and satisfy their version constraint. Conflicts must not both be
//! present. Cycles are rejected with the participating ids.

use crate::manifest::ModManifest;
use crate::version::{Constraint, Version};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
pub struct ResolvedMod {
    pub id: String,
    pub version: Version,
    pub official_only: bool,
}

#[derive(Debug, Clone)]
pub struct LoadPlan {
    /// Load order: every dependency comes before its dependents.
    pub order: Vec<String>,
    /// Edges `(before, after)` that constrained the order.
    pub edges: Vec<(String, String)>,
    pub mods: Vec<ResolvedMod>,
}

fn parse_constraint(s: &Option<String>, ctx: &str, errs: &mut Vec<String>) -> Option<Constraint> {
    match s {
        None => Some(Constraint::Any),
        Some(v) => match v.parse::<Constraint>() {
            Ok(c) => Some(c),
            Err(e) => {
                errs.push(format!("{ctx}: bad version constraint {v:?}: {e}"));
                None
            }
        },
    }
}

pub fn resolve(manifests: &[ModManifest]) -> Result<LoadPlan, Vec<String>> {
    let mut errs: Vec<String> = Vec::new();
    let mut by_id: BTreeMap<String, &ModManifest> = BTreeMap::new();

    for m in manifests {
        if m.id.is_empty() {
            errs.push("a mod has an empty id".into());
            continue;
        }
        if let Some(prev) = by_id.get(&m.id) {
            errs.push(format!(
                "duplicate mod id {:?}: {} and {}",
                m.id,
                prev.dir.display(),
                m.dir.display()
            ));
            continue;
        }
        by_id.insert(m.id.clone(), m);
    }

    // Check requires / conflicts.
    let mut edges: BTreeSet<(String, String)> = BTreeSet::new();
    for m in manifests {
        if m.id.is_empty() || by_id.get(&m.id).map(|x| !std::ptr::eq(*x, m)).unwrap_or(true) {
            continue;
        }
        for r in &m.require {
            let constraint = parse_constraint(&r.version, &format!("mod {:?} requires {:?}", m.id, r.id), &mut errs);
            match by_id.get(&r.id) {
                None => {
                    if !r.optional {
                        errs.push(format!(
                            "mod {:?} requires {:?}{}, which is not present",
                            m.id,
                            r.id,
                            r.version
                                .as_ref()
                                .map(|v| format!(" {v}"))
                                .unwrap_or_default()
                        ));
                    }
                }
                Some(dep) => {
                    let dep_ver = dep.version.parse::<Version>().ok();
                    if let (Some(c), Some(v)) = (constraint, dep_ver) {
                        if !c.matches(v) {
                            errs.push(format!(
                                "mod {:?} requires {:?} {c}, but {:?} {} is present",
                                m.id, r.id, r.id, v
                            ));
                        }
                    }
                    edges.insert((r.id.clone(), m.id.clone()));
                }
            }
        }
        for c in &m.conflict {
            if let Some(other) = by_id.get(&c.id) {
                if other.id == m.id {
                    errs.push(format!("mod {:?} conflicts with itself", m.id));
                    continue;
                }
                let constraint = parse_constraint(&c.version, &format!("mod {:?} conflicts with {:?}", m.id, c.id), &mut errs);
                let other_ver = other.version.parse::<Version>();
                // Only report once per unordered pair, under the lexicographically smaller id.
                if m.id < c.id {
                    if let (Some(con), Ok(v)) = (constraint, other_ver) {
                        if con.matches(v) {
                            errs.push(format!(
                                "mod {:?} conflicts with {:?} {v} (rule: conflicts with {:?} {con})",
                                m.id, c.id, c.id
                            ));
                        }
                    }
                }
            }
        }
        for after in &m.order.after {
            if after == &m.id {
                errs.push(format!("mod {:?} sets order.after on itself", m.id));
            } else if !by_id.contains_key(after) {
                errs.push(format!(
                    "mod {:?} is ordered after {:?}, which is not present",
                    m.id, after
                ));
            } else {
                edges.insert((after.clone(), m.id.clone()));
            }
        }
        for before in &m.order.before {
            if before == &m.id {
                errs.push(format!("mod {:?} sets order.before on itself", m.id));
            } else if !by_id.contains_key(before) {
                errs.push(format!(
                    "mod {:?} is ordered before {:?}, which is not present",
                    m.id, before
                ));
            } else {
                edges.insert((m.id.clone(), before.clone()));
            }
        }
    }

    if !errs.is_empty() {
        return Err(errs);
    }

    let ids: Vec<String> = by_id.keys().cloned().collect();

    // Kahn's algorithm with deterministic tie-break on id.
    let mut indegree: BTreeMap<&str, usize> = ids.iter().map(|s| (s.as_str(), 0)).collect();
    let mut adj: BTreeMap<&str, Vec<&str>> = ids.iter().map(|s| (s.as_str(), Vec::new())).collect();
    for (a, b) in &edges {
        adj.get_mut(a.as_str()).unwrap().push(b.as_str());
        *indegree.get_mut(b.as_str()).unwrap() += 1;
    }
    let mut ready: BTreeSet<&str> = indegree
        .iter()
        .filter(|(_, &d)| d == 0)
        .map(|(&id, _)| id)
        .collect();
    let mut order: Vec<String> = Vec::with_capacity(ids.len());
    while let Some(&id) = ready.iter().next() {
        ready.remove(id);
        order.push(id.to_string());
        for &next in &adj[id] {
            let d = indegree.get_mut(next).unwrap();
            *d -= 1;
            if *d == 0 {
                ready.insert(next);
            }
        }
    }

    if order.len() != ids.len() {
        // Find cycles among the remaining nodes for a readable error.
        let remaining: BTreeSet<&str> = ids
            .iter()
            .map(|s| s.as_str())
            .filter(|id| !order.iter().any(|o| o == id))
            .collect();
        let cycles = find_cycles(&remaining, &adj);
        let mut msgs: Vec<String> = Vec::new();
        for cyc in cycles {
            msgs.push(format!(
                "load-order cycle: {}. A dependency must load before its dependent; a mutual \
                 import between two mods should be replaced by a service/event (see plan doc 3.6).",
                cyc.join(" -> ")
            ));
        }
        if msgs.is_empty() {
            msgs.push("load-order cycle detected".into());
        }
        return Err(msgs);
    }

    let mods = order
        .iter()
        .map(|id| {
            let m = by_id[id];
            ResolvedMod {
                id: id.clone(),
                version: m.version.parse().expect("validated version"),
                official_only: m.official_only,
            }
        })
        .collect();

    Ok(LoadPlan {
        order,
        edges: edges.into_iter().collect(),
        mods,
    })
}

fn find_cycles<'a>(
    remaining: &BTreeSet<&'a str>,
    adj: &BTreeMap<&'a str, Vec<&'a str>>,
) -> Vec<Vec<String>> {
    let mut state: BTreeMap<&str, u8> = BTreeMap::new(); // 0 unvisited, 1 in stack, 2 done
    let mut stack: Vec<&'a str> = Vec::new();
    let mut out: Vec<Vec<String>> = Vec::new();

    fn dfs<'a>(
        node: &'a str,
        remaining: &BTreeSet<&'a str>,
        adj: &BTreeMap<&'a str, Vec<&'a str>>,
        state: &mut BTreeMap<&'a str, u8>,
        stack: &mut Vec<&'a str>,
        out: &mut Vec<Vec<String>>,
    ) {
        state.insert(node, 1);
        stack.push(node);
        let mut nexts: Vec<&str> = adj
            .get(node)
            .map(|v| v.iter().copied().filter(|n| remaining.contains(n)).collect())
            .unwrap_or_default();
        nexts.sort();
        for n in nexts {
            match state.get(n).copied().unwrap_or(0) {
                0 => dfs(n, remaining, adj, state, stack, out),
                1 => {
                    if let Some(pos) = stack.iter().position(|&x| x == n) {
                        let mut cyc: Vec<String> =
                            stack[pos..].iter().map(|s| s.to_string()).collect();
                        cyc.push(n.to_string());
                        out.push(cyc);
                    }
                }
                _ => {}
            }
        }
        stack.pop();
        state.insert(node, 2);
    }

    for &n in remaining {
        if state.get(n).copied().unwrap_or(0) == 0 {
            dfs(n, remaining, adj, &mut state, &mut stack, &mut out);
        }
    }
    out
}

impl LoadPlan {
    /// Renders the plan for humans / `relink.lock`.
    pub fn to_lock_toml(&self, baseline_sha256: &str) -> String {
        let mut s = String::new();
        s.push_str("# relink.lock — generated by `relink-h resolve`; commit this file.\n");
        s.push_str("lock_version = 1\n");
        s.push_str(&format!("baseline_sha256 = \"{baseline_sha256}\"\n\n"));
        s.push_str("# Load order: dependencies first.\n");
        s.push_str("order = [");
        for (i, id) in self.order.iter().enumerate() {
            if i > 0 {
                s.push_str(", ");
            }
            s.push_str(&format!("\"{id}\""));
        }
        s.push_str("]\n\n");
        for m in &self.mods {
            s.push_str("[[mod]]\n");
            s.push_str(&format!("id = \"{}\"\n", m.id));
            s.push_str(&format!("version = \"{}\"\n", m.version));
            if m.official_only {
                s.push_str("official_only = true\n");
            }
            s.push('\n');
        }
        if !self.edges.is_empty() {
            for (i, (a, b)) in self.edges.iter().enumerate() {
                if i > 0 {
                    s.push('\n');
                }
                s.push_str("[[edge]]\n");
                s.push_str(&format!("before = \"{a}\"\n"));
                s.push_str(&format!("after = \"{b}\"\n"));
            }
        }
        s
    }

    /// Human readable summary.
    pub fn describe(&self) -> String {
        let mut s = String::new();
        for (i, m) in self.mods.iter().enumerate() {
            s.push_str(&format!(
                "{:>2}. {} {}{}\n",
                i + 1,
                m.id,
                m.version,
                if m.official_only {
                    "  (official horizon-mod.toml only — no relink hooks)"
                } else {
                    ""
                }
            ));
        }
        if !self.edges.is_empty() {
            s.push_str("constraints:\n");
            for (a, b) in &self.edges {
                s.push_str(&format!("  {a} -> {b}\n"));
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: &str, version: &str) -> ModManifest {
        ModManifest {
            id: id.into(),
            version: version.into(),
            ..Default::default()
        }
    }

    #[test]
    fn dependency_loads_first() {
        let mut a = mk("a", "1.0.0");
        a.require.push(crate::manifest::RequireDecl {
            id: "b".into(),
            version: Some("^1.0".into()),
            optional: false,
        });
        let b = mk("b", "1.2.0");
        let plan = resolve(&[a, b]).unwrap();
        assert_eq!(plan.order, vec!["b".to_string(), "a".to_string()]);
    }

    #[test]
    fn order_after_and_before() {
        let mut a = mk("a", "1.0.0");
        a.order.after.push("c".into());
        let mut b = mk("b", "1.0.0");
        b.order.before.push("a".into());
        let c = mk("c", "1.0.0");
        let plan = resolve(&[a, b, c]).unwrap();
        let pos = |id: &str| plan.order.iter().position(|x| x == id).unwrap();
        assert!(pos("c") < pos("a"));
        assert!(pos("b") < pos("a"));
    }

    #[test]
    fn rejects_cycle() {
        let mut a = mk("a", "1.0.0");
        a.order.after.push("b".into());
        let mut b = mk("b", "1.0.0");
        b.order.after.push("a".into());
        let errs = resolve(&[a, b]).unwrap_err();
        assert!(errs[0].contains("cycle"), "{errs:?}");
        assert!(errs[0].contains('a') && errs[0].contains('b'));
    }

    #[test]
    fn rejects_missing_dependency_and_version_mismatch() {
        let mut a = mk("a", "1.0.0");
        a.require.push(crate::manifest::RequireDecl {
            id: "missing".into(),
            version: None,
            optional: false,
        });
        let mut b = mk("b", "1.0.0");
        b.require.push(crate::manifest::RequireDecl {
            id: "c".into(),
            version: Some(">=2.0.0".into()),
            optional: false,
        });
        let c = mk("c", "1.5.0");
        let errs = resolve(&[a, b, c]).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("not present")), "{errs:?}");
        assert!(errs.iter().any(|e| e.contains("requires \"c\" >=2.0.0")), "{errs:?}");
    }

    #[test]
    fn optional_requirement_may_be_absent() {
        let mut a = mk("a", "1.0.0");
        a.require.push(crate::manifest::RequireDecl {
            id: "maybe".into(),
            version: None,
            optional: true,
        });
        let plan = resolve(&[a]).unwrap();
        assert_eq!(plan.order, vec!["a".to_string()]);
    }

    #[test]
    fn rejects_conflict() {
        let mut a = mk("a", "1.0.0");
        a.conflict.push(crate::manifest::ConflictDecl {
            id: "b".into(),
            version: None,
        });
        let b = mk("b", "1.0.0");
        let errs = resolve(&[a, b]).unwrap_err();
        assert!(errs[0].contains("conflicts"), "{errs:?}");
    }

    #[test]
    fn conflict_with_non_matching_version_is_ok() {
        let mut a = mk("a", "1.0.0");
        a.conflict.push(crate::manifest::ConflictDecl {
            id: "b".into(),
            version: Some("<1.0.0".into()),
        });
        let b = mk("b", "1.0.0");
        assert!(resolve(&[a, b]).is_ok());
    }
}