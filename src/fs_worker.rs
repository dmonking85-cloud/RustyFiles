use crate::model::{FileEntry, PaneId, SortColumn, SortOrder};
use crossbeam_channel::{Receiver, Sender};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;

#[derive(Debug)]
pub enum FsRequest {
    LoadDir {
        pane_id: PaneId,
        tab_id: u64,
        request_id: u64,
        path: PathBuf,
        sort_column: SortColumn,
        sort_order: SortOrder,
    },
    SearchRecursive {
        pane_id: PaneId,
        tab_id: u64,
        request_id: u64,
        root: PathBuf,
        query: String,
        sort_column: SortColumn,
        sort_order: SortOrder,
    },
    CancelRequest {
        request_id: u64,
    },
}

#[derive(Debug)]
pub enum FsResponse {
    DirLoaded {
        pane_id: PaneId,
        tab_id: u64,
        request_id: u64,
        path: PathBuf,
        entries: Vec<FileEntry>,
        error: Option<String>,
    },
    SearchBatch {
        pane_id: PaneId,
        tab_id: u64,
        request_id: u64,
        entries: Vec<FileEntry>,
        done: bool,
        error: Option<String>,
    },
}

pub struct FsWorker {
    req_tx: Sender<FsRequest>,
    pub res_rx: Receiver<FsResponse>,
    next_id: AtomicU64,
}

impl FsWorker {
    pub fn spawn(repaint_ctx: egui::Context) -> Self {
        let (req_tx, req_rx) = crossbeam_channel::unbounded::<FsRequest>();
        let (res_tx, res_rx) = crossbeam_channel::unbounded::<FsResponse>();

        thread::Builder::new()
            .name("rustyfiles-fs-dispatcher".to_string())
            .spawn(move || {
                let mut cancel_tokens: HashMap<u64, Arc<AtomicBool>> = HashMap::new();

                while let Ok(req) = req_rx.recv() {
                    match req {
                        FsRequest::CancelRequest { request_id } => {
                            if let Some(flag) = cancel_tokens.get(&request_id) {
                                flag.store(true, Ordering::Relaxed);
                            }
                        }
                        FsRequest::LoadDir {
                            pane_id,
                            tab_id,
                            request_id,
                            path,
                            sort_column,
                            sort_order,
                        } => {
                            let cancel = Arc::new(AtomicBool::new(false));
                            cancel_tokens.insert(request_id, cancel.clone());
                            // Prune old tokens occasionally
                            if cancel_tokens.len() > 64 {
                                cancel_tokens.retain(|&id, _| id + 32 >= request_id);
                            }

                            let tx = res_tx.clone();
                            let ctx = repaint_ctx.clone();
                            rayon::spawn(move || {
                                let res = load_directory_entries(
                                    &path,
                                    sort_column,
                                    sort_order,
                                    &cancel,
                                );
                                if cancel.load(Ordering::Relaxed) {
                                    return;
                                }
                                let (entries, error) = match res {
                                    Ok(v) => (v, None),
                                    Err(e) => (Vec::new(), Some(e)),
                                };
                                let _ = tx.send(FsResponse::DirLoaded {
                                    pane_id,
                                    tab_id,
                                    request_id,
                                    path,
                                    entries,
                                    error,
                                });
                                ctx.request_repaint();
                            });
                        }
                        FsRequest::SearchRecursive {
                            pane_id,
                            tab_id,
                            request_id,
                            root,
                            query,
                            sort_column,
                            sort_order,
                        } => {
                            let cancel = Arc::new(AtomicBool::new(false));
                            cancel_tokens.insert(request_id, cancel.clone());
                            let tx = res_tx.clone();
                            let ctx = repaint_ctx.clone();
                            rayon::spawn(move || {
                                run_recursive_search(
                                    pane_id,
                                    tab_id,
                                    request_id,
                                    &root,
                                    &query,
                                    sort_column,
                                    sort_order,
                                    &cancel,
                                    &tx,
                                    &ctx,
                                );
                            });
                        }
                    }
                }
            })
            .expect("failed to spawn fs dispatcher thread");

        Self {
            req_tx,
            res_rx,
            next_id: AtomicU64::new(1),
        }
    }

    pub fn next_request_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn send(&self, req: FsRequest) {
        let _ = self.req_tx.send(req);
    }
}

fn load_directory_entries(
    path: &Path,
    sort_column: SortColumn,
    sort_order: SortOrder,
    cancel: &AtomicBool,
) -> Result<Vec<FileEntry>, String> {
    let read_dir = std::fs::read_dir(path)
        .map_err(|e| format!("Unable to read \"{}\": {e}", path.display()))?;

    let mut entries = Vec::with_capacity(256);
    for (idx, item) in read_dir.enumerate() {
        if idx & 0xFF == 0 && cancel.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        let Ok(dir_entry) = item else {
            continue;
        };
        let entry_path = dir_entry.path();
        let name = dir_entry.file_name().to_string_lossy().to_string();
        let Ok(meta) = dir_entry.metadata() else {
            // Fallback entry even if metadata fails on locked system/junction file
            let name_lower = name.to_lowercase();
            entries.push(FileEntry {
                name,
                name_lower,
                path: entry_path,
                ext_lower: String::new(),
                is_dir: false,
                is_hidden: false,
                size: 0,
                modified_secs: None,
                modified_display: "—".to_string(),
                size_display: "—".to_string(),
                type_display: "File".to_string(),
            });
            continue;
        };
        entries.push(FileEntry::from_metadata(entry_path, name, &meta));
    }

    if cancel.load(Ordering::Relaxed) {
        return Ok(Vec::new());
    }

    sort_entries(&mut entries, sort_column, sort_order);
    Ok(entries)
}

pub fn sort_entries(entries: &mut [FileEntry], column: SortColumn, order: SortOrder) {
    entries.par_sort_unstable_by(|a, b| {
        // Always keep folders before files, like rustyfiles / Explorer
        let dir_cmp = b.is_dir.cmp(&a.is_dir);
        if dir_cmp != std::cmp::Ordering::Equal {
            return dir_cmp;
        }

        let ord = match column {
            SortColumn::Name => natural_cmp(&a.name_lower, &b.name_lower),
            SortColumn::Extension => a
                .ext_lower
                .cmp(&b.ext_lower)
                .then_with(|| natural_cmp(&a.name_lower, &b.name_lower)),
            SortColumn::Size => a
                .size
                .cmp(&b.size)
                .then_with(|| natural_cmp(&a.name_lower, &b.name_lower)),
            SortColumn::Modified => a
                .modified_secs
                .cmp(&b.modified_secs)
                .then_with(|| natural_cmp(&a.name_lower, &b.name_lower)),
        };

        match order {
            SortOrder::Ascending => ord,
            SortOrder::Descending => ord.reverse(),
        }
    });
}

/// Fast natural sort comparison (handles numeric segments like file2 < file10).
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ai = a.as_bytes().iter().peekable();
    let mut bi = b.as_bytes().iter().peekable();

    while let (Some(&ac), Some(&bc)) = (ai.peek(), bi.peek()) {
        if ac.is_ascii_digit() && bc.is_ascii_digit() {
            let mut anum: u64 = 0;
            let mut alen = 0usize;
            while let Some(&&d) = ai.peek() {
                if !d.is_ascii_digit() {
                    break;
                }
                anum = anum.saturating_mul(10).saturating_add((d - b'0') as u64);
                alen += 1;
                ai.next();
            }

            let mut bnum: u64 = 0;
            let mut blen = 0usize;
            while let Some(&&d) = bi.peek() {
                if !d.is_ascii_digit() {
                    break;
                }
                bnum = bnum.saturating_mul(10).saturating_add((d - b'0') as u64);
                blen += 1;
                bi.next();
            }

            match anum.cmp(&bnum) {
                std::cmp::Ordering::Equal => {
                    if alen != blen {
                        return alen.cmp(&blen);
                    }
                }
                other => return other,
            }
        } else {
            let ord = ac.cmp(&bc);
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            ai.next();
            bi.next();
        }
    }

    ai.count().cmp(&bi.count())
}

#[allow(clippy::too_many_arguments)]
fn run_recursive_search(
    pane_id: PaneId,
    tab_id: u64,
    request_id: u64,
    root: &Path,
    query: &str,
    sort_column: SortColumn,
    sort_order: SortOrder,
    cancel: &AtomicBool,
    tx: &Sender<FsResponse>,
    ctx: &egui::Context,
) {
    let q_lower = query.trim().to_lowercase();
    let tokens: Vec<&str> = q_lower.split_whitespace().collect();
    let mut stack = vec![root.to_path_buf()];
    let mut batch: Vec<FileEntry> = Vec::with_capacity(128);
    const MAX_RESULTS: usize = 25_000;
    let mut total_found = 0usize;

    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) || total_found >= MAX_RESULTS {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for item in rd {
            if cancel.load(Ordering::Relaxed) || total_found >= MAX_RESULTS {
                break;
            }
            let Ok(de) = item else {
                continue;
            };
            let p = de.path();
            let name = de.file_name().to_string_lossy().to_string();
            let name_lower = name.to_lowercase();

            let Ok(meta) = de.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(p.clone());
            }

            let matches = tokens.is_empty() || tokens.iter().all(|t| name_lower.contains(t));
            if matches {
                batch.push(FileEntry::from_metadata(p, name, &meta));
                total_found += 1;

                if batch.len() >= 150 {
                    sort_entries(&mut batch, sort_column, sort_order);
                    let _ = tx.send(FsResponse::SearchBatch {
                        pane_id,
                        tab_id,
                        request_id,
                        entries: std::mem::take(&mut batch),
                        done: false,
                        error: None,
                    });
                    ctx.request_repaint();
                }
            }
        }
    }

    if !cancel.load(Ordering::Relaxed) {
        sort_entries(&mut batch, sort_column, sort_order);
        let _ = tx.send(FsResponse::SearchBatch {
            pane_id,
            tab_id,
            request_id,
            entries: batch,
            done: true,
            error: None,
        });
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::natural_cmp;
    use std::cmp::Ordering;

    #[test]
    fn test_natural_cmp() {
        assert_eq!(natural_cmp("file2.txt", "file10.txt"), Ordering::Less);
        assert_eq!(natural_cmp("img01.png", "img1.png"), Ordering::Greater);
        assert_eq!(natural_cmp("alpha", "beta"), Ordering::Less);
    }
}
