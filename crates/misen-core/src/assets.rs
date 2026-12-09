use crate::error::MisenError;
use misen_assets::{bundled_manifest, has_bundled, AssetEntry, AssetKind};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub enum ResolvedAsset {
    Bundled { kind: AssetKind, id: String },
    LocalFile { kind: AssetKind, path: PathBuf },
}

pub struct AssetRegistry {
    base_dir: PathBuf,
    cache_dir: PathBuf,
}

impl AssetRegistry {
    pub fn new(base_dir: impl Into<PathBuf>) -> Self {
        let cache_dir = dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("misen")
            .join("assets");
        Self {
            base_dir: base_dir.into(),
            cache_dir,
        }
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    pub fn list(&self, kind: Option<AssetKind>, query: Option<&str>) -> Vec<&'static AssetEntry> {
        let q = query.map(|s| s.to_lowercase());
        bundled_manifest()
            .iter()
            .filter(|e| kind.map(|k| e.kind == k).unwrap_or(true))
            .filter(|e| {
                let Some(ref q) = q else {
                    return true;
                };
                e.id.to_lowercase().contains(q)
                    || e.description.to_lowercase().contains(q)
                    || e.tags.iter().any(|t| t.to_lowercase().contains(q))
            })
            .collect()
    }

    pub fn resolve(&self, kind: AssetKind, id_or_uri: &str) -> Result<ResolvedAsset, MisenError> {
        // Support `file://path.gltf#AnimName` or `path.glb#AnimName` by stripping `#fragment` for file lookup
        let base_ref = id_or_uri.split('#').next().unwrap_or(id_or_uri);
        if let Some(rest) = base_ref.strip_prefix("builtin://") {
            if has_bundled(kind, rest) {
                return Ok(ResolvedAsset::Bundled {
                    kind,
                    id: rest.to_string(),
                });
            }
            return Err(MisenError::MissingAsset {
                kind: kind_label(kind),
                id: id_or_uri.to_string(),
                suggestion: suggest_similar(kind, rest),
            });
        }
        if let Some(rest) = base_ref.strip_prefix("file://") {
            let p = self.resolve_local_path(rest);
            if p.is_file() {
                return Ok(ResolvedAsset::LocalFile { kind, path: p });
            }
            return Err(MisenError::MissingAsset {
                kind: kind_label(kind),
                id: id_or_uri.to_string(),
                suggestion: None,
            });
        }
        if has_bundled(kind, base_ref) {
            return Ok(ResolvedAsset::Bundled {
                kind,
                id: base_ref.to_string(),
            });
        }
        // Check local relative/absolute path and cache dir
        let local = self.resolve_local_path(base_ref);
        if local.is_file() {
            return Ok(ResolvedAsset::LocalFile { kind, path: local });
        }
        let cached = self.cache_dir.join(base_ref);
        if cached.is_file() {
            return Ok(ResolvedAsset::LocalFile { kind, path: cached });
        }

        Err(MisenError::MissingAsset {
            kind: kind_label(kind),
            id: id_or_uri.to_string(),
            suggestion: suggest_similar(kind, base_ref),
        })
    }
}

impl AssetRegistry {
    fn resolve_local_path(&self, raw: &str) -> PathBuf {
        let p = PathBuf::from(raw);
        if p.is_absolute() {
            p
        } else {
            self.base_dir.join(p)
        }
    }
}

fn kind_label(kind: AssetKind) -> &'static str {
    match kind {
        AssetKind::Mannequin => "mannequin",
        AssetKind::Prop => "prop",
        AssetKind::Motion => "motion",
    }
}

pub fn suggest_similar(kind: AssetKind, input: &str) -> Option<String> {
    let target = input.to_lowercase();
    let mut best: Option<(usize, &str)> = None;
    for entry in bundled_manifest().iter().filter(|e| e.kind == kind) {
        let d = levenshtein(&target, &entry.id.to_lowercase());
        if d <= 4 && best.map(|(bd, _)| d < bd).unwrap_or(true) {
            best = Some((d, entry.id));
        }
    }
    best.map(|(_, id)| id.to_string())
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_bundled_and_suggests_typos() {
        let reg = AssetRegistry::new(".");
        assert!(reg.resolve(AssetKind::Motion, "martial_ready").is_ok());
        let err = reg.resolve(AssetKind::Motion, "martal_ready").unwrap_err();
        assert_eq!(err.exit_code(), 3);
        assert!(err.to_string().contains("martial_ready"));

        let err_case = reg.resolve(AssetKind::Motion, "sword_atack").unwrap_err();
        assert_eq!(err_case.exit_code(), 3);
        assert!(err_case.to_string().contains("Sword_Attack"));
    }
}
