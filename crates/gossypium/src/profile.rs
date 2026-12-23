use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::{Bundle, Error, Files};

/// Selection policy. The compiler treats names as opaque, case-sensitive strings.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub levels: Vec<String>,
    pub require_publish: bool,
    /// Every field must match at least one of its listed values.
    pub include: BTreeMap<String, Vec<String>>,
    /// A match on any field excludes the document.
    pub exclude: BTreeMap<String, Vec<String>>,
    /// Allowlist for additional frontmatter copied into each published body.
    pub export_metadata: Vec<String>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            levels: vec!["public".into()],
            require_publish: true,
            include: BTreeMap::new(),
            exclude: BTreeMap::new(),
            export_metadata: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Warning,
    Error,
}

/// An author-facing finding. Positions count lines and Unicode characters from one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Diagnostic {
    pub path: String,
    pub line: usize,
    pub column: usize,
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            out,
            "{}:{}:{}: {:?} [{}] {}",
            self.path, self.line, self.column, self.severity, self.code, self.message
        )
    }
}

/// Work done in one incremental build.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildStats {
    pub parsed: usize,
    pub reused: usize,
}

/// One publication snapshot. Never distribute diagnostics or compiler caches.
#[derive(Clone, Debug, Default)]
pub struct Compilation {
    pub bundle: Bundle,
    pub assets: Files,
    pub diagnostics: Vec<Diagnostic>,
    pub stats: BuildStats,
}

impl Compilation {
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }

    /// Everything needed by the runtime. Reject invalid builds before publication.
    pub fn bundle_files(&self) -> Result<Files, Error> {
        if self.has_errors() {
            return Err(Error::Invalid(
                "fix compilation errors before publishing".into(),
            ));
        }
        if self.assets.keys().ne(self.bundle.manifest.assets.keys()) {
            return Err(Error::Invalid(
                "media files do not match the manifest".into(),
            ));
        }
        let mut files = self.bundle.files()?;
        files.extend(self.assets.clone());
        Ok(files)
    }
}
