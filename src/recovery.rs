//! Autosave: every few minutes the documents with unsaved changes are written to a recovery
//! folder. If TexFlow closes without the user choosing to (crash, power cut), the next start
//! offers them back.
//!
//! Each running TexFlow has its own folder with a locked file inside: a folder whose lock can be
//! taken belongs to a TexFlow that is no longer running.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::doc::Document;

fn root() -> Option<PathBuf> {
    eframe::storage_dir("TexFlow").map(|d| d.join("recovery"))
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Meta {
    pub name: String,
    pub path: Option<PathBuf>,
    /// Unix seconds.
    pub time: u64,
}

/// The recovery folder of this TexFlow.
pub struct Session {
    dir: PathBuf,
    /// Held (locked) while TexFlow runs.
    _lock: File,
}

impl Session {
    pub fn start() -> Option<Self> {
        Self::start_in(&root()?)
    }

    fn start_in(root: &Path) -> Option<Self> {
        let dir = root.join(format!("{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis()));
        std::fs::create_dir_all(&dir).ok()?;
        let lock = File::create(dir.join("session.lock")).ok()?;
        lock.try_lock().ok()?;
        Some(Self { dir, _lock: lock })
    }

    fn files(&self, id: u64) -> (PathBuf, PathBuf) {
        (self.dir.join(format!("{id}.texf")), self.dir.join(format!("{id}.json")))
    }

    /// Writes a copy of `doc` (call from a background thread).
    pub fn write(dir: &Path, id: u64, doc: &Document) -> anyhow::Result<()> {
        let (texf, json) = (dir.join(format!("{id}.texf")), dir.join(format!("{id}.json")));
        crate::io::save_texf(doc, &texf)?;
        let meta = Meta { name: doc.name.clone(), path: doc.path.clone(), time: now_secs() };
        let tmp = json.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(&meta)?)?;
        std::fs::rename(tmp, json)?;
        Ok(())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Forgets the copy of a document (saved, closed or discarded).
    pub fn remove(&self, id: u64) {
        let (texf, json) = self.files(id);
        let _ = std::fs::remove_file(json);
        let _ = std::fs::remove_file(texf);
    }

    /// Closing normally: the folder goes away.
    pub fn end(self) {
        let dir = self.dir.clone();
        drop(self);
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A document left by a TexFlow that closed without saving it.
#[derive(Clone, Debug)]
pub struct Item {
    pub meta: Meta,
    pub file: PathBuf,
}

/// Recovery folders of TexFlows that are no longer running, with what they hold.
pub struct Orphans {
    pub dirs: Vec<PathBuf>,
    pub items: Vec<Item>,
}

pub fn orphans() -> Orphans {
    root().map_or(Orphans { dirs: Vec::new(), items: Vec::new() }, |r| orphans_in(&r))
}

fn orphans_in(root: &Path) -> Orphans {
    let mut out = Orphans { dirs: Vec::new(), items: Vec::new() };
    let Ok(rd) = std::fs::read_dir(root) else { return out };
    for e in rd.flatten() {
        let dir = e.path();
        // Still running: its lock is held.
        let Ok(lock) = File::options().write(true).open(dir.join("session.lock")) else { continue };
        if lock.try_lock().is_err() {
            continue;
        }
        drop(lock);
        let Ok(files) = std::fs::read_dir(&dir) else { continue };
        for f in files.flatten() {
            let p = f.path();
            if p.extension().is_some_and(|x| x == "json") {
                let texf = p.with_extension("texf");
                if let Ok(meta) = std::fs::read(&p).map_err(anyhow::Error::from).and_then(|b| Ok(serde_json::from_slice::<Meta>(&b)?))
                    && texf.exists()
                {
                    out.items.push(Item { meta, file: texf });
                }
            }
        }
        out.dirs.push(dir);
    }
    out.items.sort_by_key(|i| std::cmp::Reverse(i.meta.time));
    out
}

/// Deletes folders of TexFlows that are no longer running.
pub fn discard(dirs: &[PathBuf]) {
    for d in dirs {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// "5 min ago", "2 h ago"…
pub fn ago(time: u64) -> String {
    let s = now_secs().saturating_sub(time);
    match s {
        0..60 => tr!("just now", "agora há pouco").to_owned(),
        60..3600 => tr!("{} min ago", "há {} min", s / 60),
        3600..86_400 => tr!("{} h ago", "há {} h", s / 3600),
        _ => tr!("{} days ago", "há {} dias", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Layer;

    #[test]
    fn a_closed_session_is_found_and_a_running_one_is_not() {
        let root = std::env::temp_dir().join(format!("texflow-recovery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let running = Session::start_in(&root).unwrap();
        let mut doc = Document::with_layer("Brick", Layer::new("a", image::RgbaImage::new(4, 4)));
        doc.dirty = true;
        Session::write(running.dir(), 7, &doc).unwrap();
        assert!(orphans_in(&root).items.is_empty(), "a running session is not an orphan");

        // Ends without cleaning up, like a crash: the lock goes away with the file handle.
        let dir = running.dir().to_owned();
        drop(running);
        let o = orphans_in(&root);
        assert_eq!(o.dirs, vec![dir]);
        assert_eq!(o.items.len(), 1);
        assert_eq!(o.items[0].meta.name, "Brick");
        assert_eq!(crate::io::load_texf(&o.items[0].file).unwrap().layers.len(), 1);

        discard(&o.dirs);
        assert!(orphans_in(&root).dirs.is_empty());
        let s = Session::start_in(&root).unwrap();
        s.end();
        assert!(std::fs::read_dir(&root).unwrap().next().is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
