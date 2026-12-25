//! One matcher shared by quick filters, group selection and search.

use crate::t;
use crate::error::{Error, Result};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// `*.jpg;*.png|draft*` — alternatives, then exclusions after `|`.
    #[default]
    Wildcard,
    Regex,
    Contains,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Criteria {
    pub pattern: String,
    pub mode: Mode,
    pub case_sensitive: bool,
    /// Comma, semicolon or space separated, with or without dots.
    pub extensions: String,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    /// Unix seconds, inclusive.
    pub after: Option<i64>,
    pub before: Option<i64>,
    pub files: Option<bool>,
    pub dirs: Option<bool>,
    pub hidden: Option<bool>,
    pub read_only: Option<bool>,
    pub symlink: Option<bool>,
}

/// What a criterion can look at; anything with a name can provide it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Subject<'a> {
    pub name: &'a str,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: i64,
    pub hidden: bool,
    pub read_only: bool,
    pub symlink: bool,
}

enum Names {
    Any,
    Globs { include: GlobSet, exclude: GlobSet, any_included: bool },
    Regex(Regex),
    Contains(String),
}

pub struct Matcher {
    names: Names,
    exts: Vec<String>,
    c: Criteria,
}

fn globs(list: &str, case_sensitive: bool) -> Result<(GlobSet, bool)> {
    let mut b = GlobSetBuilder::new();
    let mut any = false;
    for g in list.split(';').map(str::trim).filter(|g| !g.is_empty()) {
        any = true;
        // "*.*" means every file to anyone with Total Commander habits.
        let g = if g == "*.*" { "*" } else { g };
        b.add(
            GlobBuilder::new(g)
                .case_insensitive(!case_sensitive)
                .literal_separator(false)
                .build()
                .map_err(|e| Error::invalid(t!("Invalid wildcard: {}", e.kind())))?,
        );
    }
    Ok((b.build().map_err(|e| Error::invalid(e.to_string()))?, any))
}

impl Criteria {
    pub fn matcher(&self) -> Result<Matcher> {
        let p = self.pattern.trim();
        let names = match self.mode {
            _ if p.is_empty() => Names::Any,
            Mode::Wildcard => {
                let (inc, exc) = p.split_once('|').unwrap_or((p, ""));
                let (include, any_included) = globs(inc, self.case_sensitive)?;
                Names::Globs { include, exclude: globs(exc, self.case_sensitive)?.0, any_included }
            }
            Mode::Regex => Names::Regex(RegexBuilder::new(p).case_insensitive(!self.case_sensitive).build()?),
            Mode::Contains if self.case_sensitive => Names::Contains(p.into()),
            Mode::Contains => Names::Contains(p.to_lowercase()),
        };
        let exts = self
            .extensions
            .split([',', ';', ' '])
            .map(|e| e.trim().trim_start_matches("*.").trim_start_matches('.').to_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        Ok(Matcher { names, exts, c: self.clone() })
    }
}

impl Matcher {
    pub fn matches_name(&self, name: &str) -> bool {
        match &self.names {
            Names::Any => true,
            Names::Globs { include, exclude, any_included } => {
                (!any_included || include.is_match(name)) && !exclude.is_match(name)
            }
            Names::Regex(r) => r.is_match(name),
            Names::Contains(n) if self.c.case_sensitive => name.contains(n.as_str()),
            Names::Contains(n) => name.to_lowercase().contains(n.as_str()),
        }
    }
    pub fn matches(&self, s: &Subject) -> bool {
        let c = &self.c;
        let is = |want: Option<bool>, have: bool| want.is_none_or(|w| w == have);
        if s.is_dir && c.dirs == Some(false) || !s.is_dir && c.files == Some(false) {
            return false;
        }
        if !is(c.hidden, s.hidden) || !is(c.read_only, s.read_only) || !is(c.symlink, s.symlink) {
            return false;
        }
        if c.after.is_some_and(|t| s.mtime < t) || c.before.is_some_and(|t| s.mtime > t) {
            return false;
        }
        // Folder sizes are unknown, so a size condition can only match files.
        if (c.min_size.is_some() || c.max_size.is_some())
            && (s.is_dir || c.min_size.is_some_and(|n| s.size < n) || c.max_size.is_some_and(|n| s.size > n))
        {
            return false;
        }
        if !self.exts.is_empty() {
            let ext = s.name.rsplit_once('.').map(|(_, e)| e.to_lowercase());
            if s.is_dir || !ext.is_some_and(|e| self.exts.contains(&e)) {
                return false;
            }
        }
        self.matches_name(s.name)
    }
}
