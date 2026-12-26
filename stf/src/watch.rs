use crate::files::is_scan_file;
use crate::jail::is_hidden_incoming;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

#[derive(Default)]
pub struct ArrivalTracker {
    pending: HashMap<PathBuf, Pending>,
}

struct Pending {
    size: u64,
    stable_since: Instant,
    modified: SystemTime,
}

impl ArrivalTracker {
    pub fn poll_ready(&mut self, root: &Path) -> Vec<PathBuf> {
        let mut ready = Vec::new();
        let mut seen = HashMap::new();
        walk(root, &mut |path| {
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if is_hidden_incoming(&name) || !is_scan_file(&name) {
                return;
            }
            let Ok(meta) = std::fs::metadata(&path) else {
                return;
            };
            if !meta.is_file() {
                return;
            }
            seen.insert(path.clone(), (meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
        });

        let now = Instant::now();
        for (path, (size, modified)) in &seen {
            match self.pending.get_mut(path) {
                Some(p) if p.size == *size && p.modified == *modified => {
                    if now.duration_since(p.stable_since) >= Duration::from_millis(1200)
                        && file_complete(path)
                    {
                        ready.push(path.clone());
                    }
                }
                Some(p) => {
                    p.size = *size;
                    p.modified = *modified;
                    p.stable_since = now;
                }
                None => {
                    self.pending.insert(
                        path.clone(),
                        Pending {
                            size: *size,
                            stable_since: now,
                            modified: *modified,
                        },
                    );
                }
            }
        }
        self.pending.retain(|p, _| seen.contains_key(p));
        for path in &ready {
            self.pending.remove(path);
        }
        ready
    }
}

fn walk(dir: &Path, f: &mut impl FnMut(PathBuf)) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for ent in rd.flatten() {
        let path = ent.path();
        let name = ent.file_name().to_string_lossy().into_owned();
        if name.starts_with(".stf-") {
            continue;
        }
        if path.is_dir() {
            walk(&path, f);
        } else {
            f(path);
        }
    }
}

pub fn file_complete(path: &Path) -> bool {
    File::open(path).is_ok() && exclusive_ok(path)
}

fn exclusive_ok(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .is_ok()
    }
    #[cfg(not(windows))]
    {
        File::open(path).is_ok()
    }
}
