//! One versioned JSON file, saved atomically, with one backup.

use remindeer_core::model::{State, FORMAT_VERSION};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

const FILE: &str = "tasks.json";
const BACKUP: &str = "tasks.bak.json";
const TEMP: &str = "tasks.tmp";

pub struct Store {
    pub dir: PathBuf,
}

#[derive(Debug)]
pub enum Loaded {
    Fresh(State),
    Ok(State),
    /// The main file was unusable; the text says what was done about it.
    Recovered(State, String),
}

impl Store {
    /// `REMINDEER_DATA_DIR` overrides the location, for portable use and testing.
    pub fn locate() -> Result<Self, String> {
        let dir = match std::env::var_os("REMINDEER_DATA_DIR").filter(|v| !v.is_empty()) {
            Some(dir) => PathBuf::from(dir),
            None => PathBuf::from(std::env::var_os("APPDATA").ok_or("APPDATA is not set")?).join("Remindeer"),
        };
        fs::create_dir_all(&dir).map_err(|e| format!("Can't create {}: {e}", dir.display()))?;
        Ok(Self { dir })
    }

    /// An error means "don't start": carrying on could overwrite the user's tasks.
    pub fn load(&self) -> Result<Loaded, String> {
        let main = self.dir.join(FILE);
        let backup = self.dir.join(BACKUP);
        match read(&main)? {
            Contents::Valid(state) => Ok(Loaded::Ok(state)),
            Contents::Missing => Ok(match read(&backup)? {
                Contents::Valid(state) => {
                    Loaded::Recovered(state, "Your task file was missing, so the backup was restored.".into())
                }
                Contents::Missing => Loaded::Fresh(State::default()),
                Contents::Corrupt => {
                    // It may be the only copy, so it mustn't become the next backup's victim.
                    self.set_aside(&backup, "backup-unreadable")?;
                    let notice = "Your task file was missing and its backup unreadable. The backup was kept aside.";
                    Loaded::Recovered(State::default(), notice.into())
                }
            }),
            Contents::Corrupt => {
                self.set_aside(&main, "unreadable")?;
                let (state, outcome) = match read(&backup)? {
                    Contents::Valid(state) => (state, "the backup was restored"),
                    Contents::Missing => (State::default(), "a new one was started"),
                    Contents::Corrupt => {
                        self.set_aside(&backup, "backup-unreadable")?;
                        (State::default(), "so was the backup, so a new one was started")
                    }
                };
                Ok(Loaded::Recovered(state, format!("Your task file was unreadable. It was kept aside and {outcome}.")))
            }
        }
    }

    fn set_aside(&self, path: &Path, label: &str) -> Result<(), String> {
        let stamp = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
        fs::rename(path, self.dir.join(format!("tasks.{label}-{stamp}.json")))
            .map_err(|e| format!("{} is unreadable and can't be set aside: {e}", path.display()))
    }

    pub fn save(&self, state: &State) -> Result<(), String> {
        let main = self.dir.join(FILE);
        let temp = self.dir.join(TEMP);
        let write = || -> std::io::Result<()> {
            let json = serde_json::to_vec_pretty(state)?;
            let mut file = File::create(&temp)?;
            file.write_all(&json)?;
            file.sync_all()?;
            drop(file);
            if main.exists() {
                // A backup that can't be written is no reason to lose the newest change.
                let _ = fs::copy(&main, self.dir.join(BACKUP));
            }
            fs::rename(&temp, &main)
        };
        write().map_err(|e| format!("Couldn't save your tasks: {e}"))
    }
}

#[allow(clippy::large_enum_variant, reason = "short-lived, and only one at a time")]
enum Contents {
    Valid(State),
    Missing,
    Corrupt,
}

fn read(path: &Path) -> Result<Contents, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Contents::Missing),
        Err(e) => return Err(format!("Can't read {}: {e}", path.display())),
    };
    // Notepad may add a BOM.
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else { return Ok(Contents::Corrupt) };
    if value.get("version").and_then(|v| v.as_u64()).is_some_and(|v| v > u64::from(FORMAT_VERSION)) {
        return Err(format!("{} was saved by a newer Remindeer. Update the app to open it.", path.display()));
    }
    Ok(match serde_json::from_value::<State>(value) {
        Ok(mut state) => {
            state.sanitize();
            Contents::Valid(state)
        }
        Err(_) => Contents::Corrupt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("remindeer-test-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Store { dir }
    }

    fn with_next_id(next_id: u64) -> State {
        State { next_id, ..State::default() }
    }

    #[test]
    fn round_trips_and_keeps_one_backup() {
        let store = store("round");
        assert!(matches!(store.load(), Ok(Loaded::Fresh(_))));
        store.save(&with_next_id(5)).unwrap();
        store.save(&with_next_id(9)).unwrap();
        assert!(matches!(store.load(), Ok(Loaded::Ok(s)) if s.next_id == 9));
        assert!(matches!(read(&store.dir.join(BACKUP)), Ok(Contents::Valid(s)) if s.next_id == 5));
        fs::remove_dir_all(store.dir).unwrap();
    }

    #[test]
    fn corrupt_file_is_set_aside_and_backup_restored() {
        let store = store("corrupt");
        store.save(&with_next_id(5)).unwrap();
        store.save(&with_next_id(9)).unwrap();
        fs::write(store.dir.join(FILE), "{ broken").unwrap();
        assert!(matches!(store.load(), Ok(Loaded::Recovered(s, _)) if s.next_id == 5));
        let mut files = fs::read_dir(&store.dir).unwrap().flatten();
        assert!(files.any(|e| e.file_name().to_string_lossy().contains("unreadable")));
        drop(files);
        fs::remove_dir_all(store.dir).unwrap();
    }

    #[test]
    fn newer_format_is_never_overwritten() {
        let store = store("newer");
        fs::write(store.dir.join(FILE), r#"{"version":99}"#).unwrap();
        assert!(store.load().is_err());
        assert!(store.dir.join(FILE).exists());
        fs::remove_dir_all(store.dir).unwrap();
    }

    #[test]
    fn corrupt_backup_is_kept_when_it_is_the_only_copy() {
        let store = store("backup");
        fs::write(store.dir.join(BACKUP), "{ my tasks, broken").unwrap();
        assert!(matches!(store.load(), Ok(Loaded::Recovered(..))));
        store.save(&with_next_id(2)).unwrap();
        store.save(&with_next_id(3)).unwrap();
        let mut files = fs::read_dir(&store.dir).unwrap().flatten();
        assert!(files.any(|e| fs::read_to_string(e.path()).unwrap().contains("my tasks")));
        drop(files);
        fs::remove_dir_all(store.dir).unwrap();
    }

    #[test]
    fn a_locked_backup_does_not_block_saving() {
        use std::os::windows::fs::OpenOptionsExt;
        let store = store("locked");
        store.save(&with_next_id(1)).unwrap();
        store.save(&with_next_id(2)).unwrap();
        let lock = fs::OpenOptions::new().read(true).share_mode(1).open(store.dir.join(BACKUP)).unwrap();
        store.save(&with_next_id(3)).unwrap();
        assert!(matches!(store.load(), Ok(Loaded::Ok(s)) if s.next_id == 3));
        drop(lock);
        fs::remove_dir_all(store.dir).unwrap();
    }

    #[test]
    fn hand_edited_file_with_bom_loads() {
        let store = store("bom");
        fs::write(store.dir.join(FILE), "\u{feff}{\"version\":1,\"next_id\":1,\"tasks\":[]}").unwrap();
        assert!(matches!(store.load(), Ok(Loaded::Ok(_))));
        fs::remove_dir_all(store.dir).unwrap();
    }
}
