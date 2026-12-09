use crate::platform::{self, RgbaBitmap};
use crossbeam_channel::{Receiver, Sender};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::thread;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum IconKey {
    Folder,
    Extension(String),
    ExactPath(PathBuf),
    Thumbnail(PathBuf),
}

struct IconJob {
    key: IconKey,
    path: PathBuf,
    is_dir: bool,
    size: i32,
    thumbnail: bool,
}

struct IconResult {
    key: IconKey,
    bitmap: Option<RgbaBitmap>,
}

pub struct IconCache {
    textures: HashMap<IconKey, Option<egui::TextureHandle>>,
    thumb_lru: VecDeque<IconKey>,
    pending: HashSet<IconKey>,
    job_tx: Sender<IconJob>,
    res_rx: Receiver<IconResult>,
}

impl IconCache {
    pub fn spawn(repaint_ctx: egui::Context) -> Self {
        // Bounded job queue prevents flooding when scrolling rapidly through 100k+ entries
        let (job_tx, job_rx) = crossbeam_channel::bounded::<IconJob>(96);
        let (res_tx, res_rx) = crossbeam_channel::unbounded::<IconResult>();

        thread::Builder::new()
            .name("rustyfiles-shell-icons".to_string())
            .spawn(move || {
                platform::init_thread_com();
                while let Ok(job) = job_rx.recv() {
                    let bitmap = if job.thumbnail {
                        platform::extract_shell_thumbnail(&job.path, job.size)
                            .or_else(|| platform::extract_shell_icon(&job.path, job.is_dir, job.size))
                    } else {
                        platform::extract_shell_icon(&job.path, job.is_dir, job.size)
                    };
                    let _ = res_tx.send(IconResult {
                        key: job.key,
                        bitmap,
                    });
                    repaint_ctx.request_repaint();
                }
            })
            .expect("failed to spawn icon worker");

        Self {
            textures: HashMap::new(),
            thumb_lru: VecDeque::new(),
            pending: HashSet::new(),
            job_tx,
            res_rx,
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(res) = self.res_rx.try_recv() {
            self.pending.remove(&res.key);
            let tex = res.bitmap.map(|bmp| {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [bmp.width as usize, bmp.height as usize],
                    &bmp.rgba,
                );
                let tex_name = format!("shell_icon_{:?}", res.key);
                ctx.load_texture(tex_name, image, egui::TextureOptions::LINEAR)
            });

            if matches!(res.key, IconKey::Thumbnail(_)) {
                self.thumb_lru.push_back(res.key.clone());
                while self.thumb_lru.len() > 512 {
                    if let Some(oldest) = self.thumb_lru.pop_front() {
                        self.textures.remove(&oldest);
                    }
                }
            }
            self.textures.insert(res.key, tex);
        }
    }

    pub fn get_small_icon(
        &mut self,
        path: &Path,
        is_dir: bool,
        ext_lower: &str,
    ) -> Option<egui::TextureId> {
        let key = if is_dir {
            IconKey::Folder
        } else if matches!(ext_lower, "exe" | "lnk" | "ico" | "scr" | "cur") {
            IconKey::ExactPath(path.to_path_buf())
        } else if ext_lower.is_empty() {
            IconKey::Extension("__none__".to_string())
        } else {
            IconKey::Extension(ext_lower.to_string())
        };

        if let Some(entry) = self.textures.get(&key) {
            return entry.as_ref().map(|t| t.id());
        }

        if !self.pending.contains(&key) {
            let job = IconJob {
                key: key.clone(),
                path: path.to_path_buf(),
                is_dir,
                size: 16,
                thumbnail: false,
            };
            if self.job_tx.try_send(job).is_ok() {
                self.pending.insert(key);
            }
        }
        None
    }

    pub fn get_thumbnail(
        &mut self,
        path: &Path,
        is_dir: bool,
        ext_lower: &str,
    ) -> Option<egui::TextureId> {
        let key = if is_dir {
            IconKey::Folder
        } else {
            IconKey::Thumbnail(path.to_path_buf())
        };

        if let Some(entry) = self.textures.get(&key) {
            return entry.as_ref().map(|t| t.id());
        }

        if !self.pending.contains(&key) {
            let job = IconJob {
                key: key.clone(),
                path: path.to_path_buf(),
                is_dir,
                size: 96,
                thumbnail: !is_dir,
            };
            if self.job_tx.try_send(job).is_ok() {
                self.pending.insert(key);
            }
        }
        self.get_small_icon(path, is_dir, ext_lower)
    }
}
