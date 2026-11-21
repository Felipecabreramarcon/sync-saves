use crate::db;
use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const REFRESH_INTERVAL: Duration = Duration::from_secs(2);

pub fn start_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        if let Err(error) = watch_saves(&app) {
            log::error!("Save watcher stopped: {error}");
        }
    });
}

fn watch_saves(app: &AppHandle) -> notify::Result<()> {
    let (tx, rx) = channel();
    let mut watcher = RecommendedWatcher::new(tx, Config::default())?;
    let mut registered = HashMap::<PathBuf, RecursiveMode>::new();
    let mut games = Vec::new();
    let mut next_refresh = Instant::now();

    loop {
        if Instant::now() >= next_refresh {
            match get_watched_games(app) {
                Ok(updated) => {
                    games = updated;
                    let mut desired = HashMap::new();
                    for (_, path) in &games {
                        // Watching the parent also catches the atomic replacement of a save.
                        if let Some(parent) = path.parent().filter(|parent| parent.is_dir()) {
                            desired
                                .entry(parent.to_path_buf())
                                .or_insert(RecursiveMode::NonRecursive);
                        }
                        if path.is_dir() {
                            desired.insert(path.clone(), RecursiveMode::Recursive);
                        }
                    }

                    registered.retain(|path, mode| {
                        let keep = desired.get(path) == Some(mode);
                        if !keep {
                            let _ = watcher.unwatch(path);
                        }
                        keep
                    });
                    for (path, mode) in desired {
                        if !registered.contains_key(&path) && watcher.watch(&path, mode).is_ok() {
                            registered.insert(path, mode);
                        }
                    }
                }
                Err(error) => log::warn!("Could not refresh the list of save paths: {error}"),
            }
            next_refresh = Instant::now() + REFRESH_INTERVAL;
        }

        match rx.recv_timeout(next_refresh.saturating_duration_since(Instant::now())) {
            Ok(Ok(event)) => {
                if event.kind.is_remove()
                    || matches!(
                        event.kind,
                        notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
                    )
                {
                    for path in &event.paths {
                        if registered.get(path) == Some(&RecursiveMode::Recursive) {
                            registered.remove(path);
                            let _ = watcher.unwatch(path);
                            next_refresh = Instant::now();
                        }
                    }
                }
                emit_save_changes(app, &games, &event);
            }
            Ok(Err(error)) => log::warn!("Save watcher event failed: {error}"),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn get_watched_games(app: &AppHandle) -> rusqlite::Result<Vec<(String, PathBuf)>> {
    let conn = db::get_connection(app)?;
    let mut query = conn.prepare(
        "SELECT id, local_path FROM games_cache
         WHERE sync_enabled = 1 AND local_path IS NOT NULL AND local_path != ''",
    )?;
    let rows = query.query_map([], |row| {
        Ok((row.get(0)?, PathBuf::from(row.get::<_, String>(1)?)))
    })?;
    rows.collect()
}

fn emit_save_changes(app: &AppHandle, games: &[(String, PathBuf)], event: &Event) {
    if !(event.kind.is_create() || event.kind.is_modify() || event.kind.is_remove()) {
        return;
    }
    for (id, path) in games {
        if path.exists() && event.paths.iter().any(|changed| changed.starts_with(path)) {
            let _ = app.emit("sync-required", id);
        }
    }
}
