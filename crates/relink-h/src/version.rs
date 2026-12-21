//! Minimal semantic versions and constraints: `*`, `=x.y.z`, `>=`, `>`, `<=`, `<`, `^x.y.z`.

use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    pub fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self { major, minor, patch }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl FromStr for Version {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim().trim_start_matches('v');
        // Ignore pre-release / build metadata suffixes: `1.2.3-beta.1` -> `1.2.3`.
        let core = s.split(['-', '+']).next().unwrap_or(s);
        let parts: Vec<&str> = core.split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return Err(format!("invalid version {s:?}: expected major[.minor[.patch]]"));
        }
        let mut nums = [0u64; 3];
        for (i, p) in parts.iter().enumerate() {
            nums[i] = p
                .parse::<u64>()
                .map_err(|_| format!("invalid version {s:?}: {p:?} is not a number"))?;
        }
        Ok(Version::new(nums[0], nums[1], nums[2]))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Constraint {
    Any,
    Exact(Version),
    Gt(Version),
    Ge(Version),
    Lt(Version),
    Le(Version),
    Caret(Version),
}

impl Constraint {
    pub fn matches(&self, v: Version) -> bool {
        match self {
            Constraint::Any => true,
            Constraint::Exact(x) => v == *x,
            Constraint::Gt(x) => v > *x,
            Constraint::Ge(x) => v >= *x,
            Constraint::Lt(x) => v < *x,
            Constraint::Le(x) => v <= *x,
            Constraint::Caret(x) => {
                if v < *x {
                    return false;
                }
                // ^x.y.z: same major (or same minor for 0.x, or same patch for 0.0.x).
                if x.major > 0 {
                    v.major == x.major
                } else if x.minor > 0 {
                    v.major == 0 && v.minor == x.minor
                } else {
                    v.major == 0 && v.minor == 0 && v.patch == x.patch
                }
            }
        }
    }
}

impl fmt::Display for Constraint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Constraint::Any => write!(f, "*"),
            Constraint::Exact(v) => write!(f, "={v}"),
            Constraint::Gt(v) => write!(f, ">{v}"),
            Constraint::Ge(v) => write!(f, ">={v}"),
            Constraint::Lt(v) => write!(f, "<{v}"),
            Constraint::Le(v) => write!(f, "<={v}"),
            Constraint::Caret(v) => write!(f, "^{v}"),
        }
    }
}

impl FromStr for Constraint {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        if s.is_empty() || s == "*" {
            return Ok(Constraint::Any);
        }
        let (op, rest) = if let Some(r) = s.strip_prefix(">=") {
            (">=", r)
        } else if let Some(r) = s.strip_prefix("<=") {
            ("<=", r)
        } else if let Some(r) = s.strip_prefix('^') {
            ("^", r)
        } else if let Some(r) = s.strip_prefix('>') {
            (">", r)
        } else if let Some(r) = s.strip_prefix('<') {
            ("<", r)
        } else if let Some(r) = s.strip_prefix('=') {
            ("=", r)
        } else {
            ("=", s)
        };
        let v: Version = rest.trim().parse()?;
        Ok(match op {
            "=" => Constraint::Exact(v),
            ">" => Constraint::Gt(v),
            ">=" => Constraint::Ge(v),
            "<" => Constraint::Lt(v),
            "<=" => Constraint::Le(v),
            "^" => Constraint::Caret(v),
            _ => unreachable!(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        s.parse().unwrap()
    }
    fn c(s: &str) -> Constraint {
        s.parse().unwrap()
    }

    #[test]
    fn versions() {
        assert_eq!(v("1.2.3"), Version::new(1, 2, 3));
        assert_eq!(v("v1.2"), Version::new(1, 2, 0));
        assert_eq!(v("1.2.3-beta.1"), Version::new(1, 2, 3));
        assert!("1.2.3.4".parse::<Version>().is_err());
        assert!("x.y.z".parse::<Version>().is_err());
        assert!(v("1.2.3") > v("1.2.2"));
        assert!(v("1.10.0") > v("1.9.9"));
    }

    #[test]
    fn constraints() {
        assert!(c("*").matches(v("9.9.9")));
        assert!(c("=1.2.3").matches(v("1.2.3")));
        assert!(!c("=1.2.3").matches(v("1.2.4")));
        assert!(c(">=1.2.3").matches(v("1.2.3")));
        assert!(c(">1.2.3").matches(v("1.2.4")));
        assert!(!c(">1.2.3").matches(v("1.2.3")));
        assert!(c("<2.0.0").matches(v("1.9.9")));
        assert!(c("<=2.0.0").matches(v("2.0.0")));
        // caret
        assert!(c("^1.2.3").matches(v("1.9.0")));
        assert!(!c("^1.2.3").matches(v("2.0.0")));
        assert!(!c("^1.2.3").matches(v("1.2.2")));
        assert!(c("^0.2.3").matches(v("0.2.9")));
        assert!(!c("^0.2.3").matches(v("0.3.0")));
        assert!(c("^0.0.3").matches(v("0.0.3")));
        assert!(!c("^0.0.3").matches(v("0.0.4")));
    }
}