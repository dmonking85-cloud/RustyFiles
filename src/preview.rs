use crate::model::{format_size, system_time_to_string};
use crossbeam_channel::{Receiver, Sender};
use image::GenericImageView;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewMode {
    Auto,
    Hex,
}

#[derive(Debug)]
pub struct PreviewRequest {
    pub seq: u64,
    pub path: PathBuf,
    pub mode: PreviewMode,
}

#[derive(Clone, Debug)]
pub enum PreviewContent {
    Loading,
    Image {
        width: u32,
        height: u32,
        orig_width: u32,
        orig_height: u32,
        rgba: Vec<u8>,
    },
    Text {
        text: String,
        truncated: bool,
        total_bytes: u64,
    },
    Hex {
        dump: String,
        total_bytes: u64,
    },
    Directory {
        dirs: usize,
        files: usize,
        immediate_bytes: u64,
    },
    Error(String),
}

#[derive(Clone, Debug)]
pub struct PreviewPayload {
    pub seq: u64,
    pub path: PathBuf,
    pub title: String,
    pub metadata_rows: Vec<(String, String)>,
    pub content: PreviewContent,
}

pub struct PreviewWorker {
    req_tx: Sender<PreviewRequest>,
    pub res_rx: Receiver<PreviewPayload>,
    latest_seq: std::sync::Arc<AtomicU64>,
}

impl PreviewWorker {
    pub fn spawn(repaint_ctx: egui::Context) -> Self {
        let (req_tx, req_rx) = crossbeam_channel::unbounded::<PreviewRequest>();
        let (res_tx, res_rx) = crossbeam_channel::unbounded::<PreviewPayload>();
        let latest_seq = std::sync::Arc::new(AtomicU64::new(0));
        let seq_ref = latest_seq.clone();

        thread::Builder::new()
            .name("rustyfiles-quicklook".to_string())
            .spawn(move || {
                while let Ok(mut req) = req_rx.recv() {
                    // Drain queued requests so rapid arrow-key navigation skips stale previews
                    while let Ok(newer) = req_rx.try_recv() {
                        req = newer;
                    }
                    if req.seq < seq_ref.load(Ordering::Relaxed) {
                        continue;
                    }
                    let payload = build_preview(&req);
                    let _ = res_tx.send(payload);
                    repaint_ctx.request_repaint();
                }
            })
            .expect("failed to spawn preview worker");

        Self {
            req_tx,
            res_rx,
            latest_seq,
        }
    }

    pub fn request(&self, path: PathBuf, mode: PreviewMode) -> u64 {
        let seq = self.latest_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.req_tx.send(PreviewRequest { seq, path, mode });
        seq
    }
}

fn build_preview(req: &PreviewRequest) -> PreviewPayload {
    let path = &req.path;
    let title = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());

    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) => {
            return PreviewPayload {
                seq: req.seq,
                path: path.clone(),
                title,
                metadata_rows: vec![("Path".into(), path.display().to_string())],
                content: PreviewContent::Error(format!("Cannot inspect item: {e}")),
            };
        }
    };

    let mut metadata_rows = vec![
        ("Location".into(), path.display().to_string()),
        (
            "Kind".into(),
            if meta.is_dir() {
                "Folder".into()
            } else {
                path.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| format!("{} File", e.to_uppercase()))
                    .unwrap_or_else(|| "File".into())
            },
        ),
        (
            "Size".into(),
            if meta.is_dir() {
                "—".into()
            } else {
                format!("{} ({} bytes)", format_size(meta.len()), meta.len())
            },
        ),
        ("Modified".into(), system_time_to_string(meta.modified())),
        ("Created".into(), system_time_to_string(meta.created())),
        (
            "Read-only".into(),
            if meta.permissions().readonly() {
                "Yes"
            } else {
                "No"
            }
            .into(),
        ),
    ];

    if meta.is_dir() {
        let mut dirs = 0usize;
        let mut files = 0usize;
        let mut immediate_bytes = 0u64;
        if let Ok(rd) = std::fs::read_dir(path) {
            for entry in rd.take(50_000).flatten() {
                if let Ok(m) = entry.metadata() {
                    if m.is_dir() {
                        dirs += 1;
                    } else {
                        files += 1;
                        immediate_bytes = immediate_bytes.saturating_add(m.len());
                    }
                }
            }
        }
        metadata_rows.push((
            "Contents".into(),
            format!("{dirs} folders, {files} files ({})", format_size(immediate_bytes)),
        ));
        return PreviewPayload {
            seq: req.seq,
            path: path.clone(),
            title,
            metadata_rows,
            content: PreviewContent::Directory {
                dirs,
                files,
                immediate_bytes,
            },
        };
    }

    let total_bytes = meta.len();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if req.mode == PreviewMode::Auto && is_image_ext(&ext) && total_bytes <= 64 * 1024 * 1024 {
        if let Ok(img) = image::open(path) {
            let (orig_w, orig_h) = img.dimensions();
            let resized = if orig_w > 1600 || orig_h > 1600 {
                img.thumbnail(1600, 1600)
            } else {
                img
            };
            let rgba_img = resized.to_rgba8();
            let (w, h) = rgba_img.dimensions();
            metadata_rows.push(("Dimensions".into(), format!("{orig_w} × {orig_h} px")));
            return PreviewPayload {
                seq: req.seq,
                path: path.clone(),
                title,
                metadata_rows,
                content: PreviewContent::Image {
                    width: w,
                    height: h,
                    orig_width: orig_w,
                    orig_height: orig_h,
                    rgba: rgba_img.into_raw(),
                },
            };
        }
    }

    let max_read = if req.mode == PreviewMode::Hex {
        16 * 1024
    } else {
        256 * 1024
    };

    let Ok(mut file) = File::open(path) else {
        return PreviewPayload {
            seq: req.seq,
            path: path.clone(),
            title,
            metadata_rows,
            content: PreviewContent::Error("Permission denied or file is locked".into()),
        };
    };

    let mut buf = vec![0u8; max_read.min(total_bytes as usize)];
    let n = file.read(&mut buf).unwrap_or(0);
    buf.truncate(n);

    if req.mode == PreviewMode::Hex || looks_binary(&buf) {
        let slice = &buf[..buf.len().min(16 * 1024)];
        return PreviewPayload {
            seq: req.seq,
            path: path.clone(),
            title,
            metadata_rows,
            content: PreviewContent::Hex {
                dump: format_hex_dump(slice),
                total_bytes,
            },
        };
    }

    let text = String::from_utf8_lossy(&buf).into_owned();
    PreviewPayload {
        seq: req.seq,
        path: path.clone(),
        title,
        metadata_rows,
        content: PreviewContent::Text {
            text,
            truncated: total_bytes > n as u64,
            total_bytes,
        },
    }
}

fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "ico" | "tif" | "tiff"
    )
}

pub fn looks_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(4096)];
    if sample.is_empty() {
        return false;
    }
    if sample.contains(&0) {
        return true;
    }
    let non_text = sample
        .iter()
        .filter(|&&b| b < 0x09 || (b > 0x0D && b < 0x20))
        .count();
    non_text * 10 > sample.len()
}

pub fn format_hex_dump(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 4);
    for (row_idx, chunk) in bytes.chunks(16).enumerate() {
        let offset = row_idx * 16;
        let _ = write!(out, "{offset:08X}  ");
        for i in 0..16 {
            if let Some(b) = chunk.get(i) {
                let _ = write!(out, "{b:02X} ");
            } else {
                out.push_str("   ");
            }
            if i == 7 {
                out.push(' ');
            }
        }
        out.push_str(" |");
        for &b in chunk {
            let ch = if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                '.'
            };
            out.push(ch);
        }
        out.push_str("|\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_looks_binary() {
        assert!(!looks_binary(b"Hello, Rust on Windows 8.1!\nLine 2\tOK"));
        assert!(looks_binary(b"MZ\x90\x00\x03\x00\x00\x00"));
    }

    #[test]
    fn test_hex_dump() {
        let dump = format_hex_dump(b"ABC\x00");
        assert!(dump.contains("00000000  41 42 43 00"));
        assert!(dump.contains("|ABC.|"));
    }
}
