use crate::error::{Result, StfError};
use std::path::{Component, Path, PathBuf};

/// Resolve a client-supplied path so it cannot leave `root`.
/// `..` is rejected instead of being rewritten, so an escape attempt fails.
pub fn resolve_under(root: &Path, cwd: &str, target: &str) -> Result<PathBuf> {
    let root = normalize_root(root)?;
    let mut parts: Vec<String> = Vec::new();

    let raw = target.replace('\\', "/");
    let start_from_root = raw.starts_with('/');
    if !start_from_root {
        for p in cwd.replace('\\', "/").split('/') {
            if p.is_empty() || p == "." {
                continue;
            }
            if p == ".." {
                return Err(StfError::new("路徑不可離開掃描資料夾。"));
            }
            parts.push(p.to_string());
        }
    }

    for p in raw.split('/') {
        if p.is_empty() || p == "." {
            continue;
        }
        if p == ".." {
            return Err(StfError::new("路徑不可離開掃描資料夾。"));
        }
        if p.contains('\0') || p.contains(':') {
            return Err(StfError::new("路徑含有不允許的字元。"));
        }
        parts.push(p.to_string());
    }

    let mut full = root.clone();
    for part in &parts {
        full.push(part);
    }
    ensure_inside(&root, &full)?;
    Ok(full)
}

pub fn virtual_path(root: &Path, full: &Path) -> Result<String> {
    let root = normalize_root(root)?;
    let full = if full.exists() {
        std::fs::canonicalize(full).unwrap_or_else(|_| full.to_path_buf())
    } else {
        full.to_path_buf()
    };
    ensure_inside(&root, &full)?;
    let rel = full.strip_prefix(&root).unwrap_or(Path::new(""));
    let mut out = String::from("/");
    let joined = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");
    out.push_str(&joined);
    if out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    Ok(out)
}

fn normalize_root(root: &Path) -> Result<PathBuf> {
    if root.exists() {
        std::fs::canonicalize(root).map_err(|e| StfError::new(format!("無法讀取掃描資料夾：{e}")))
    } else {
        Ok(root.to_path_buf())
    }
}

fn ensure_inside(root: &Path, candidate: &Path) -> Result<()> {
    let root_s = slash_lower(root);
    let cand_s = slash_lower(candidate);
    if cand_s == root_s || cand_s.starts_with(&(root_s.clone() + "/")) {
        return Ok(());
    }
    // Not-yet-created files: check the parent if it exists.
    if let Some(parent) = candidate.parent() {
        if parent.exists() {
            if let Ok(parent_c) = std::fs::canonicalize(parent) {
                let parent_s = slash_lower(&parent_c);
                if parent_s == root_s || parent_s.starts_with(&(root_s + "/")) {
                    return Ok(());
                }
            }
        } else {
            let parent_s = slash_lower(parent);
            if parent_s == root_s || parent_s.starts_with(&(slash_lower(root) + "/")) {
                return Ok(());
            }
        }
    }
    Err(StfError::new("路徑不可離開掃描資料夾。"))
}

fn slash_lower(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

pub fn is_hidden_incoming(name: &str) -> bool {
    name.starts_with(".stf-") || name.ends_with(".stf-part")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn rejects_parent_escape() {
        let dir = tempfile::tempdir().unwrap();
        let err = resolve_under(dir.path(), "/", "../secret").unwrap_err();
        assert!(err.message.contains("離開"));
        let err = resolve_under(dir.path(), "/inbox", "../../windows").unwrap_err();
        assert!(err.message.contains("離開"));
    }

    #[test]
    fn keeps_chinese_name_inside_root() {
        let dir = tempfile::tempdir().unwrap();
        let path = resolve_under(dir.path(), "/", "掃描文件.pdf").unwrap();
        assert!(path.ends_with("掃描文件.pdf"));
        fs::write(&path, b"ok").unwrap();
        let virt = virtual_path(dir.path(), &path).unwrap();
        assert_eq!(virt, "/掃描文件.pdf");
    }
}
