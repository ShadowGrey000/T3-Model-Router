use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Project {
    pub files: usize,
    pub bytes: u64,
    pub partial: bool,
    terms: BTreeMap<String, u64>,
}

fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| (3..=40).contains(&w.len()))
        .map(|w| w.to_ascii_lowercase())
        .collect()
}

impl Project {
    // Metadata only. Bound traversal even for generated trees and skip reparse points.
    pub fn scan(root: &Path) -> Self {
        let mut p = Self::default();
        if !root.is_absolute() || root.parent().is_none() {
            return p;
        }
        let mut pending = vec![(root.to_owned(), 0)];
        let mut left = 12000;
        while let Some((dir, depth)) = pending.pop() {
            let Ok(entries) = fs::read_dir(dir) else {
                p.partial = true;
                continue;
            };
            for item in entries {
                if left == 0 {
                    p.partial = true;
                    return p;
                }
                left -= 1;
                let Ok(entry) = item else {
                    p.partial = true;
                    continue;
                };
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if name.starts_with('.')
                    || matches!(
                        name.as_str(),
                        "target"
                            | "node_modules"
                            | "build"
                            | "dist"
                            | "vendor"
                            | "release"
                            | "bin-cache"
                            | "obj"
                            | "coverage"
                            | "__pycache__"
                            | "venv"
                            | "out"
                            | "missions"
                    )
                {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    p.partial = true;
                    continue;
                };
                #[cfg(windows)]
                if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
                    continue;
                }
                if meta.is_dir() {
                    if depth < 12 {
                        pending.push((entry.path(), depth + 1))
                    } else {
                        p.partial = true
                    }
                    continue;
                }
                if !meta.is_file()
                    || !matches!(
                        name.rsplit('.').next().unwrap_or(""),
                        "rs" | "toml"
                            | "ts"
                            | "tsx"
                            | "js"
                            | "jsx"
                            | "cjs"
                            | "mjs"
                            | "css"
                            | "html"
                            | "vue"
                            | "svelte"
                            | "py"
                            | "java"
                            | "kt"
                            | "swift"
                            | "go"
                            | "cpp"
                            | "c"
                            | "h"
                            | "hpp"
                            | "cs"
                            | "xaml"
                            | "rb"
                            | "php"
                            | "sql"
                            | "ps1"
                            | "sh"
                            | "md"
                            | "yaml"
                            | "yml"
                            | "dart"
                            | "lua"
                    )
                {
                    continue;
                }
                let bytes = meta.len().min(256_000);
                p.files += 1;
                p.bytes += bytes;
                for word in words(name.rsplit_once('.').unwrap().0) {
                    if p.terms.len() < 2048 || p.terms.contains_key(&word) {
                        *p.terms.entry(word).or_default() += bytes;
                    }
                }
            }
        }
        p
    }

    pub(super) fn context(&self, goal: &str, kind: &str) -> i32 {
        if self.files == 0 {
            return 0;
        }
        let terms = words(goal);
        let matched = terms
            .iter()
            .filter_map(|word| self.terms.get(word))
            .fold(0u64, |sum, n| sum.saturating_add(*n))
            .min(self.bytes);
        let scale = match kind {
            "Inspect" | "Review" => 45,
            "Verify" => 25,
            "Explain" | "Write" => 12,
            _ => 32,
        };
        let scope = (self.bytes as f64).sqrt() * scale as f64 / 10.0;
        (scope as i32).min(16000)
            + (matched / 8).min(24000) as i32
            + terms.len().min(100) as i32 * 28
    }
}

#[test]
fn scan_weights_related_sources_and_skips_build_outputs() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("target")).unwrap();
    fs::write(dir.path().join("target/generated.rs"), "ignored").unwrap();
    fs::write(dir.path().join("accounts.rs"), "x".repeat(8192)).unwrap();
    let project = Project::scan(dir.path());
    assert_eq!(project.files, 1);
    assert_eq!(project.bytes, 8192);
    assert!(
        project.context("edit accounts", "Change") > project.context("edit controls", "Change")
    );
}
