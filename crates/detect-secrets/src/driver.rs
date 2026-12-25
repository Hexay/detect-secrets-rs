//! `SecretsCollection.scan_files`: scanning many files at once.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use pycompat::path::{join, relpath, to_local};

use crate::collection::Collection;
use crate::crash::{Result, crash};
use crate::scan::Engine;
use crate::secret::Secret;
use crate::settings::Settings;

/// Python raises `RecursionError` long before this; it only has to outlast that limit.
const STACK_SIZE: usize = 64 << 20;

/// `scan_file` for one named file. The result is keyed by the name as given.
pub fn scan_one(engine: &Engine, root: &str, filename: &str, into: &mut Collection) -> Result<()> {
    let key = to_local(filename);
    let secrets = engine.scan_file(&join(root, &key))?;
    into.extend(&key, secrets);
    Ok(())
}

pub fn scan_many(settings: &Settings, root: &str, files: &[String], cores: Option<i64>) -> Result<Collection> {
    let mut out = Collection::default();
    if let [file] = files {
        scan_one(&Engine::new(settings)?, root, file, &mut out)?;
        return Ok(out);
    }
    let threads = match cores.filter(|&n| n != 0) {
        None => std::thread::available_parallelism().map_or(1, usize::from),
        Some(n) if n < 0 => return crash("ValueError: Number of processes must be at least 1"),
        Some(n) => n as usize,
    };
    let engine = Engine::new(&settings.for_worker())?;
    for secrets in scan_parallel(&engine, root, files, threads.min(files.len().max(1)))? {
        if let Some(first) = secrets.first() {
            let key = relpath(&first.filename, root);
            out.extend(&key, secrets);
        }
    }
    Ok(out)
}

fn scan_parallel(engine: &Engine, root: &str, files: &[String], threads: usize) -> Result<Vec<Vec<Secret>>> {
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Ok(Vec::new()));
    let work = || {
        while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
            let result = engine.scan_file(&join(root, file));
            if matches!(&result, Ok(secrets) if secrets.is_empty()) {
                continue;
            }
            let mut found = found.lock().expect("no panics while locked");
            match result {
                Ok(secrets) => {
                    if let Ok(all) = found.as_mut() {
                        all.push(secrets);
                    }
                }
                Err(stop) => {
                    *found = Err(stop);
                    next.store(files.len(), Ordering::Relaxed);
                }
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..threads {
            std::thread::Builder::new().stack_size(STACK_SIZE).spawn_scoped(scope, work).expect("spawn a scan thread");
        }
    });
    found.into_inner().expect("no panics while locked")
}
