use crate::security;
use crate::workspace::is_supported_doc;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub struct WorkspaceWatcher(pub Mutex<Option<RecommendedWatcher>>);

impl WorkspaceWatcher {
    pub fn new() -> Self {
        Self(Mutex::new(None))
    }

    pub fn watch(&self, app: AppHandle, canon_root: &Path) -> Result<(), String> {
        let app_handle = app.clone();
        let pending_batch: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
        let flush_scheduled: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));

        let batch_cb = pending_batch.clone();
        let sched_cb = flush_scheduled.clone();

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(event) = res {
                match event.kind {
                    EventKind::Modify(_)
                    | EventKind::Create(_)
                    | EventKind::Remove(_)
                    | EventKind::Any
                    | EventKind::Other => {
                        let paths: Vec<String> = event
                            .paths
                            .into_iter()
                            .filter(|p| is_supported_doc(p))
                            .map(|p| {
                                security::resolve_canonical(&p)
                                    .unwrap_or_else(|_| security::normalize_display_path(&p))
                                    .to_string_lossy()
                                    .to_string()
                            })
                            .collect();
                        if paths.is_empty() {
                            return;
                        }
                        if let Ok(mut set) = batch_cb.lock() {
                            for p in paths {
                                set.insert(p);
                            }
                        }
                        let should_spawn = if let Ok(mut flag) = sched_cb.lock() {
                            if !*flag {
                                *flag = true;
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        };
                        if should_spawn {
                            let batch_emit = batch_cb.clone();
                            let sched_emit = sched_cb.clone();
                            let app_emit = app_handle.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(Duration::from_millis(350));
                                let collected: Vec<String> = batch_emit
                                    .lock()
                                    .map(|mut s| s.drain().collect())
                                    .unwrap_or_default();
                                if let Ok(mut flag) = sched_emit.lock() {
                                    *flag = false;
                                }
                                if !collected.is_empty() {
                                    let _ = app_emit.emit("kerno://file-changed", collected);
                                }
                            });
                        }
                    }
                    _ => {}
                }
            }
        })
        .map_err(|e| format!("[IO_ERROR] 初始化目录监听失败: {e}"))?;

        watcher
            .watch(canon_root, RecursiveMode::Recursive)
            .map_err(|e| format!("[IO_ERROR] 监听目录失败: {e}"))?;

        if let Ok(mut guard) = self.0.lock() {
            *guard = Some(watcher);
        }
        Ok(())
    }
}
