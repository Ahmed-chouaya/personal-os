//! A scratch directory owned by one test.
//!
//! `cargo test` runs every test of a binary in one process, in parallel threads, so a path built from
//! `std::process::id()` is shared by all of them: one test's cleanup deletes another test's workspace and
//! the failure looks random. Each Scratch carries its own test name and a counter, and removes only what
//! it created when it is dropped (which also cleans up when the test panics).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub struct Scratch(PathBuf);

impl Scratch {
    /// `label` names the test, so a directory left behind says which test made it.
    pub fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("posd-{label}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory in the temp dir");
        Scratch(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
