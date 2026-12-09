use crate::platform;
use crossbeam_channel::{Receiver, Sender};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    Copy,
    Move,
    RecycleDelete,
    PermanentDelete,
    Rename,
    CreateFolder,
}

#[derive(Clone, Debug)]
pub struct OpProgress {
    pub job_id: u64,
    pub kind: OpKind,
    pub label: String,
    pub current_item: String,
    pub files_done: usize,
    pub files_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub bytes_per_sec: f64,
    pub finished: bool,
    pub cancelled: bool,
    pub error: Option<String>,
    pub affected_dirs: Vec<PathBuf>,
    pub undo_record: Option<UndoAction>,
}

#[derive(Clone, Debug)]
pub enum UndoAction {
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    CreateFolder {
        created: PathBuf,
    },
    Move {
        /// (original_src, moved_dst)
        pairs: Vec<(PathBuf, PathBuf)>,
    },
    Copy {
        created_destinations: Vec<PathBuf>,
    },
}

impl UndoAction {
    pub fn description(&self) -> String {
        match self {
            UndoAction::Rename { from, to } => format!(
                "Undo Rename ({} -> {})",
                to.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
                from.file_name().and_then(|n| n.to_str()).unwrap_or("?")
            ),
            UndoAction::CreateFolder { created } => format!(
                "Undo New Folder ({})",
                created.file_name().and_then(|n| n.to_str()).unwrap_or("?")
            ),
            UndoAction::Move { pairs } => format!("Undo Move ({} item(s))", pairs.len()),
            UndoAction::Copy {
                created_destinations,
            } => format!("Undo Copy ({} item(s))", created_destinations.len()),
        }
    }
}

#[derive(Debug)]
pub enum FileOpRequest {
    CopyOrMove {
        job_id: u64,
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        is_move: bool,
    },
    Delete {
        job_id: u64,
        paths: Vec<PathBuf>,
        permanent: bool,
        hwnd_raw: Option<isize>,
    },
    Rename {
        job_id: u64,
        src: PathBuf,
        new_name: String,
    },
    CreateFolder {
        job_id: u64,
        parent_dir: PathBuf,
        name: String,
    },
    Undo {
        job_id: u64,
        action: UndoAction,
    },
    Cancel {
        job_id: u64,
    },
}

pub struct FileOpsEngine {
    req_tx: Sender<FileOpRequest>,
    pub progress_rx: Receiver<OpProgress>,
    next_job_id: AtomicU64,
    cancel_flags: Arc<std::sync::Mutex<HashMap<u64, Arc<AtomicBool>>>>,
}

impl FileOpsEngine {
    pub fn spawn(repaint_ctx: egui::Context) -> Self {
        let (req_tx, req_rx) = crossbeam_channel::unbounded::<FileOpRequest>();
        let (progress_tx, progress_rx) = crossbeam_channel::unbounded::<OpProgress>();
        let cancel_flags: Arc<std::sync::Mutex<HashMap<u64, Arc<AtomicBool>>>> =
            Arc::new(std::sync::Mutex::new(HashMap::new()));
        let cancel_map = cancel_flags.clone();

        thread::Builder::new()
            .name("rustyfiles-file-ops".to_string())
            .spawn(move || {
                while let Ok(req) = req_rx.recv() {
                    match req {
                        FileOpRequest::Cancel { job_id } => {
                            if let Ok(guard) = cancel_map.lock() {
                                if let Some(flag) = guard.get(&job_id) {
                                    flag.store(true, Ordering::Relaxed);
                                }
                            }
                        }
                        other => {
                            let job_id = match &other {
                                FileOpRequest::CopyOrMove { job_id, .. }
                                | FileOpRequest::Delete { job_id, .. }
                                | FileOpRequest::Rename { job_id, .. }
                                | FileOpRequest::CreateFolder { job_id, .. }
                                | FileOpRequest::Undo { job_id, .. } => *job_id,
                                FileOpRequest::Cancel { .. } => unreachable!(),
                            };

                            let cancel = Arc::new(AtomicBool::new(false));
                            if let Ok(mut guard) = cancel_map.lock() {
                                guard.insert(job_id, cancel.clone());
                            }

                            let tx = progress_tx.clone();
                            let ctx = repaint_ctx.clone();
                            let map_ref = cancel_map.clone();

                            thread::Builder::new()
                                .name(format!("rustyfiles-op-{job_id}"))
                                .spawn(move || {
                                    execute_job(other, &cancel, &tx, &ctx);
                                    if let Ok(mut guard) = map_ref.lock() {
                                        guard.remove(&job_id);
                                    }
                                    ctx.request_repaint();
                                })
                                .ok();
                        }
                    }
                }
            })
            .expect("failed to spawn file ops engine");

        Self {
            req_tx,
            progress_rx,
            next_job_id: AtomicU64::new(1),
            cancel_flags,
        }
    }

    pub fn next_job_id(&self) -> u64 {
        self.next_job_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn submit(&self, req: FileOpRequest) {
        let _ = self.req_tx.send(req);
    }

    pub fn cancel(&self, job_id: u64) {
        if let Ok(guard) = self.cancel_flags.lock() {
            if let Some(flag) = guard.get(&job_id) {
                flag.store(true, Ordering::Relaxed);
            }
        }
        let _ = self.req_tx.send(FileOpRequest::Cancel { job_id });
    }
}

fn execute_job(
    req: FileOpRequest,
    cancel: &AtomicBool,
    tx: &Sender<OpProgress>,
    ctx: &egui::Context,
) {
    match req {
        FileOpRequest::CopyOrMove {
            job_id,
            sources,
            dest_dir,
            is_move,
        } => run_copy_or_move(job_id, &sources, &dest_dir, is_move, cancel, tx, ctx),
        FileOpRequest::Delete {
            job_id,
            paths,
            permanent,
            hwnd_raw,
        } => run_delete(job_id, &paths, permanent, hwnd_raw, cancel, tx, ctx),
        FileOpRequest::Rename {
            job_id,
            src,
            new_name,
        } => run_rename(job_id, &src, &new_name, tx, ctx),
        FileOpRequest::CreateFolder {
            job_id,
            parent_dir,
            name,
        } => run_create_folder(job_id, &parent_dir, &name, tx, ctx),
        FileOpRequest::Undo { job_id, action } => run_undo(job_id, action, cancel, tx, ctx),
        FileOpRequest::Cancel { .. } => {}
    }
}

fn send_progress(tx: &Sender<OpProgress>, ctx: &egui::Context, p: OpProgress) {
    let _ = tx.send(p);
    ctx.request_repaint();
}

fn unique_dest_path(dest_dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dest_dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let path_ref = Path::new(file_name);
    let stem = path_ref
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name);
    let ext = path_ref.extension().and_then(|e| e.to_str());

    for n in 1..10_000 {
        let name = match ext {
            Some(e) if !e.is_empty() => {
                if n == 1 {
                    format!("{stem} - Copy.{e}")
                } else {
                    format!("{stem} - Copy ({n}).{e}")
                }
            }
            _ => {
                if n == 1 {
                    format!("{file_name} - Copy")
                } else {
                    format!("{file_name} - Copy ({n})")
                }
            }
        };
        let p = dest_dir.join(name);
        if !p.exists() {
            return p;
        }
    }
    dest_dir.join(format!("{file_name}_copy"))
}

fn count_tree_size(paths: &[PathBuf], cancel: &AtomicBool) -> (usize, u64) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut stack: Vec<PathBuf> = paths.to_vec();

    while let Some(p) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&p) {
                for entry in rd.flatten() {
                    stack.push(entry.path());
                }
            }
        } else {
            files += 1;
            bytes = bytes.saturating_add(meta.len());
        }
    }
    (files.max(paths.len()), bytes)
}

fn run_copy_or_move(
    job_id: u64,
    sources: &[PathBuf],
    dest_dir: &Path,
    is_move: bool,
    cancel: &AtomicBool,
    tx: &Sender<OpProgress>,
    ctx: &egui::Context,
) {
    let kind = if is_move { OpKind::Move } else { OpKind::Copy };
    let label = if is_move {
        format!("Moving {} item(s)", sources.len())
    } else {
        format!("Copying {} item(s)", sources.len())
    };

    let (files_total, bytes_total) = count_tree_size(sources, cancel);
    let started = Instant::now();
    let mut files_done = 0usize;
    let mut bytes_done = 0u64;
    let mut last_emit = Instant::now();

    let mut affected_dirs = vec![dest_dir.to_path_buf()];
    for s in sources {
        if let Some(parent) = s.parent() {
            if !affected_dirs.iter().any(|d| d == parent) {
                affected_dirs.push(parent.to_path_buf());
            }
        }
    }

    let mut moved_pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut copied_dests: Vec<PathBuf> = Vec::new();
    let mut first_err: Option<String> = None;

    for src in sources {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Some(fname) = src.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let dst = unique_dest_path(dest_dir, fname);

        // Prevent copying/moving a folder inside itself
        if dst.starts_with(src) && src.is_dir() {
            first_err = Some(format!(
                "Cannot {} \"{}\" into itself",
                if is_move { "move" } else { "copy" },
                src.display()
            ));
            break;
        }

        if is_move {
            // Fast path: atomic same-volume rename!
            if std::fs::rename(src, &dst).is_ok() {
                moved_pairs.push((src.clone(), dst.clone()));
                files_done += 1;
                if let Ok(m) = std::fs::metadata(&dst) {
                    if m.is_file() {
                        bytes_done = bytes_done.saturating_add(m.len());
                    }
                }
                continue;
            }
        }

        match copy_recursive_with_progress(
            src,
            &dst,
            cancel,
            &mut files_done,
            &mut bytes_done,
            files_total,
            bytes_total,
            started,
            &mut last_emit,
            job_id,
            kind,
            &label,
            tx,
            ctx,
        ) {
            Ok(()) => {
                if is_move {
                    let rm_res = if src.is_dir() {
                        std::fs::remove_dir_all(src)
                    } else {
                        std::fs::remove_file(src)
                    };
                    if let Err(e) = rm_res {
                        first_err = Some(format!(
                            "Copied to \"{}\" but failed to remove source \"{}\": {e}",
                            dst.display(),
                            src.display()
                        ));
                    } else {
                        moved_pairs.push((src.clone(), dst));
                    }
                } else {
                    copied_dests.push(dst);
                }
            }
            Err(e) => {
                first_err = Some(e);
                break;
            }
        }
    }

    let cancelled = cancel.load(Ordering::Relaxed);
    let undo_record = if cancelled || first_err.is_some() {
        None
    } else if is_move && !moved_pairs.is_empty() {
        Some(UndoAction::Move { pairs: moved_pairs })
    } else if !is_move && !copied_dests.is_empty() {
        Some(UndoAction::Copy {
            created_destinations: copied_dests,
        })
    } else {
        None
    };

    let elapsed = started.elapsed().as_secs_f64().max(0.001);
    send_progress(
        tx,
        ctx,
        OpProgress {
            job_id,
            kind,
            label,
            current_item: String::new(),
            files_done,
            files_total,
            bytes_done,
            bytes_total,
            bytes_per_sec: bytes_done as f64 / elapsed,
            finished: true,
            cancelled,
            error: first_err,
            affected_dirs,
            undo_record,
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn copy_recursive_with_progress(
    src: &Path,
    dst: &Path,
    cancel: &AtomicBool,
    files_done: &mut usize,
    bytes_done: &mut u64,
    files_total: usize,
    bytes_total: u64,
    started: Instant,
    last_emit: &mut Instant,
    job_id: u64,
    kind: OpKind,
    label: &str,
    tx: &Sender<OpProgress>,
    ctx: &egui::Context,
) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(());
    }

    let meta = std::fs::symlink_metadata(src)
        .map_err(|e| format!("Failed to stat \"{}\": {e}", src.display()))?;

    if meta.is_dir() {
        std::fs::create_dir_all(dst)
            .map_err(|e| format!("Failed to create folder \"{}\": {e}", dst.display()))?;
        let rd = std::fs::read_dir(src)
            .map_err(|e| format!("Failed to read folder \"{}\": {e}", src.display()))?;
        for item in rd {
            if cancel.load(Ordering::Relaxed) {
                return Ok(());
            }
            let entry = item.map_err(|e| format!("Directory iteration error: {e}"))?;
            let child_src = entry.path();
            let child_dst = dst.join(entry.file_name());
            copy_recursive_with_progress(
                &child_src,
                &child_dst,
                cancel,
                files_done,
                bytes_done,
                files_total,
                bytes_total,
                started,
                last_emit,
                job_id,
                kind,
                label,
                tx,
                ctx,
            )?;
        }
        return Ok(());
    }

    let mut reader = File::open(src)
        .map_err(|e| format!("Failed to open source \"{}\": {e}", src.display()))?;
    let mut writer = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst)
        .map_err(|e| format!("Failed to create destination \"{}\": {e}", dst.display()))?;

    let current_name = src
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    let mut buf = vec![0u8; 256 * 1024];

    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(writer);
            let _ = std::fs::remove_file(dst);
            return Ok(());
        }
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Read error on \"{}\": {e}", src.display()))?;
        if n == 0 {
            break;
        }
        writer
            .write_all(&buf[..n])
            .map_err(|e| format!("Write error on \"{}\": {e}", dst.display()))?;
        *bytes_done = bytes_done.saturating_add(n as u64);

        if last_emit.elapsed().as_millis() >= 60 {
            *last_emit = Instant::now();
            let elapsed = started.elapsed().as_secs_f64().max(0.001);
            send_progress(
                tx,
                ctx,
                OpProgress {
                    job_id,
                    kind,
                    label: label.to_string(),
                    current_item: current_name.clone(),
                    files_done: *files_done,
                    files_total,
                    bytes_done: *bytes_done,
                    bytes_total,
                    bytes_per_sec: *bytes_done as f64 / elapsed,
                    finished: false,
                    cancelled: false,
                    error: None,
                    affected_dirs: Vec::new(),
                    undo_record: None,
                },
            );
        }
    }

    *files_done += 1;
    Ok(())
}

fn run_delete(
    job_id: u64,
    paths: &[PathBuf],
    permanent: bool,
    hwnd_raw: Option<isize>,
    cancel: &AtomicBool,
    tx: &Sender<OpProgress>,
    ctx: &egui::Context,
) {
    let kind = if permanent {
        OpKind::PermanentDelete
    } else {
        OpKind::RecycleDelete
    };
    let label = if permanent {
        format!("Permanently deleting {} item(s)", paths.len())
    } else {
        format!("Moving {} item(s) to Recycle Bin", paths.len())
    };

    let mut affected_dirs = Vec::new();
    for p in paths {
        if let Some(parent) = p.parent() {
            if !affected_dirs.iter().any(|d| d == parent) {
                affected_dirs.push(parent.to_path_buf());
            }
        }
    }

    let mut err: Option<String> = None;
    let mut done = 0usize;

    if !permanent {
        match platform::move_to_recycle_bin(paths, hwnd_raw) {
            Ok(()) => done = paths.len(),
            Err(e) => err = Some(e),
        }
    } else {
        for p in paths {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let res = if p.is_dir() {
                std::fs::remove_dir_all(p)
            } else {
                std::fs::remove_file(p)
            };
            match res {
                Ok(()) => done += 1,
                Err(e) => {
                    err = Some(format!("Failed to delete \"{}\": {e}", p.display()));
                    break;
                }
            }
        }
    }

    send_progress(
        tx,
        ctx,
        OpProgress {
            job_id,
            kind,
            label,
            current_item: String::new(),
            files_done: done,
            files_total: paths.len(),
            bytes_done: 0,
            bytes_total: 0,
            bytes_per_sec: 0.0,
            finished: true,
            cancelled: cancel.load(Ordering::Relaxed),
            error: err,
            affected_dirs,
            undo_record: None,
        },
    );
}

fn run_rename(
    job_id: u64,
    src: &Path,
    new_name: &str,
    tx: &Sender<OpProgress>,
    ctx: &egui::Context,
) {
    let Some(parent) = src.parent() else {
        return;
    };
    let dst = parent.join(new_name);
    let (error, undo_record) = if dst.exists() {
        (
            Some(format!("Destination \"{}\" already exists", dst.display())),
            None,
        )
    } else {
        match std::fs::rename(src, &dst) {
            Ok(()) => (
                None,
                Some(UndoAction::Rename {
                    from: src.to_path_buf(),
                    to: dst,
                }),
            ),
            Err(e) => (Some(format!("Rename failed: {e}")), None),
        }
    };

    send_progress(
        tx,
        ctx,
        OpProgress {
            job_id,
            kind: OpKind::Rename,
            label: format!("Rename to {new_name}"),
            current_item: String::new(),
            files_done: if error.is_none() { 1 } else { 0 },
            files_total: 1,
            bytes_done: 0,
            bytes_total: 0,
            bytes_per_sec: 0.0,
            finished: true,
            cancelled: false,
            error,
            affected_dirs: vec![parent.to_path_buf()],
            undo_record,
        },
    );
}

fn run_create_folder(
    job_id: u64,
    parent_dir: &Path,
    name: &str,
    tx: &Sender<OpProgress>,
    ctx: &egui::Context,
) {
    let target = parent_dir.join(name);
    let (error, undo_record) = if target.exists() {
        (
            Some(format!("Folder \"{}\" already exists", target.display())),
            None,
        )
    } else {
        match std::fs::create_dir(&target) {
            Ok(()) => (None, Some(UndoAction::CreateFolder { created: target })),
            Err(e) => (Some(format!("Failed to create folder: {e}")), None),
        }
    };

    send_progress(
        tx,
        ctx,
        OpProgress {
            job_id,
            kind: OpKind::CreateFolder,
            label: format!("Create folder {name}"),
            current_item: String::new(),
            files_done: if error.is_none() { 1 } else { 0 },
            files_total: 1,
            bytes_done: 0,
            bytes_total: 0,
            bytes_per_sec: 0.0,
            finished: true,
            cancelled: false,
            error,
            affected_dirs: vec![parent_dir.to_path_buf()],
            undo_record,
        },
    );
}

fn run_undo(
    job_id: u64,
    action: UndoAction,
    cancel: &AtomicBool,
    tx: &Sender<OpProgress>,
    ctx: &egui::Context,
) {
    let label = action.description();
    let mut affected_dirs = Vec::new();
    let mut err: Option<String> = None;

    match action {
        UndoAction::Rename { from, to } => {
            if let Some(p) = from.parent() {
                affected_dirs.push(p.to_path_buf());
            }
            if let Err(e) = std::fs::rename(&to, &from) {
                err = Some(format!("Undo rename failed: {e}"));
            }
        }
        UndoAction::CreateFolder { created } => {
            if let Some(p) = created.parent() {
                affected_dirs.push(p.to_path_buf());
            }
            if let Err(e) = std::fs::remove_dir(&created) {
                err = Some(format!("Undo folder creation failed: {e}"));
            }
        }
        UndoAction::Move { pairs } => {
            for (orig_src, moved_dst) in pairs {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                if let Some(p) = orig_src.parent() {
                    if !affected_dirs.iter().any(|d| d == p) {
                        affected_dirs.push(p.to_path_buf());
                    }
                }
                if let Some(p) = moved_dst.parent() {
                    if !affected_dirs.iter().any(|d| d == p) {
                        affected_dirs.push(p.to_path_buf());
                    }
                }
                if let Err(e) = std::fs::rename(&moved_dst, &orig_src) {
                    err = Some(format!(
                        "Undo move failed for \"{}\": {e}",
                        moved_dst.display()
                    ));
                    break;
                }
            }
        }
        UndoAction::Copy {
            created_destinations,
        } => {
            for dst in created_destinations {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                if let Some(p) = dst.parent() {
                    if !affected_dirs.iter().any(|d| d == p) {
                        affected_dirs.push(p.to_path_buf());
                    }
                }
                let res = if dst.is_dir() {
                    std::fs::remove_dir_all(&dst)
                } else {
                    std::fs::remove_file(&dst)
                };
                if let Err(e) = res {
                    err = Some(format!("Undo copy failed for \"{}\": {e}", dst.display()));
                    break;
                }
            }
        }
    }

    send_progress(
        tx,
        ctx,
        OpProgress {
            job_id,
            kind: OpKind::Move,
            label,
            current_item: String::new(),
            files_done: 1,
            files_total: 1,
            bytes_done: 0,
            bytes_total: 0,
            bytes_per_sec: 0.0,
            finished: true,
            cancelled: false,
            error: err,
            affected_dirs,
            undo_record: None,
        },
    );
}
