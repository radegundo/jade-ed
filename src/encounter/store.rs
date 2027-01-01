use super::{HIGH_LINE_START, ROOMS, model::Sheet};
use crate::save::{SaveMap, checked_geometry};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::atomic::{AtomicU64, Ordering},
};
static SEQUENCE: AtomicU64 = AtomicU64::new(0);
const LEGACY: [&str; 11] = [
    "test",
    "station",
    "atrium",
    "foundry",
    "observatory",
    "sample",
    "cloister",
    "tidal",
    "nightfall",
    "nf_gallery",
    "nf_platform",
];
pub(super) fn valid(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 64
        && n.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
fn err(e: std::io::Error) -> String {
    e.to_string()
}
fn bytes(p: &Path) -> Result<Vec<u8>, String> {
    let md = fs::symlink_metadata(p).map_err(err)?;
    if !md.is_file() || md.len() > 16 * 1024 * 1024 {
        return Err("Expected a regular project file under 16 MiB".into());
    }
    fs::read(p).map_err(err)
}
fn write(p: &Path, b: &[u8]) -> Result<(), String> {
    let mut f = fs::File::create_new(p).map_err(err)?;
    f.write_all(b).and_then(|_| f.sync_all()).map_err(err)
}
fn directory(p: &Path) -> Result<(), String> {
    if !fs::symlink_metadata(p).map_err(err)?.is_dir() {
        return Err("Expected a real directory".into());
    }
    Ok(())
}
fn sync_dir(p: &Path) -> Result<(), String> {
    fs::File::open(p).and_then(|f| f.sync_all()).map_err(err)
}
fn unique(parent: &Path, kind: &str) -> PathBuf {
    parent.join(format!(
        ".{kind}-{}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ))
}
// A child starting on another thread can briefly inherit an open file
// description. Release the advisory lock when this transaction ends, even
// if another handle to that description is still open.
struct SaveLock(fs::File);
impl Drop for SaveLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

#[test]
fn a_duplicate_handle_cannot_extend_the_save_transaction() {
    let dir = Scratch::make(&std::env::temp_dir()).unwrap();
    let path = dir.0.join(".lock");
    let file = fs::File::create(&path).unwrap();
    file.try_lock().unwrap();
    let inherited = file.try_clone().unwrap();
    let guard = SaveLock(file);
    let next = fs::File::open(&path).unwrap();
    assert!(matches!(next.try_lock(), Err(fs::TryLockError::WouldBlock)));
    drop(guard);
    next.try_lock().unwrap();
    drop(inherited);
}
struct Scratch(PathBuf);
impl Scratch {
    fn make(parent: &Path) -> Result<Self, String> {
        let p = unique(parent, "draft");
        fs::create_dir(&p).map_err(err)?;
        Ok(Self(p))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Revision {
    pub name: String,
    pub version: u32,
}
#[derive(Debug)]
pub(super) enum SaveFailure {
    Name,
    Lock,
    Busy,
    Conflict,
    Moved,
    Storage(String),
    Validation(String),
}

impl SaveFailure {
    pub fn advice(&self) -> &'static str {
        match self {
            Self::Name => {
                "Choose a new pair name with up to 64 letters, digits, hyphens or underscores. Built-in names are reserved."
            }
            Self::Busy => "Another editor is saving. Wait a moment, then retry.",
            Self::Lock => {
                "The save lock is unavailable. Check that encounter-workshop is writable and its .lock path can hold a regular file, then retry."
            }
            Self::Conflict => {
                "Another revision owns this pair name. Keep editing and choose a new name to save a copy."
            }
            Self::Moved => {
                "The saved pair has moved. Restore its folder and retry, or save your draft under a new name."
            }
            Self::Storage(_) => {
                "The revision could not be written. Check the workshop folder, write access and available space, then retry."
            }
            Self::Validation(_) => {
                "Nightfall could not validate the pair. Keep editing and use Check to review the geometry and encounter."
            }
        }
    }
}

impl From<String> for SaveFailure {
    fn from(detail: String) -> Self {
        Self::Storage(detail)
    }
}

pub(super) struct Project {
    pub assets: PathBuf,
    pub library: PathBuf,
    pub game: Option<PathBuf>,
}
impl Default for Project {
    fn default() -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let game = std::env::var_os("JADE_NIGHTFALL_GAME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|e| Some(e.parent()?.join("jade")).filter(|p| p.is_file()))
            });
        Self {
            assets: cwd.join("assets"),
            library: cwd.join("encounter-workshop"),
            game,
        }
    }
}
#[derive(Clone)]
pub(super) struct Pair {
    pub geometry: SaveMap,
    pub sheet: Sheet,
}
impl Project {
    fn prepare(&self) -> Result<(), String> {
        fs::create_dir_all(&self.library).map_err(err)?;
        directory(&self.library)
    }
    pub fn saved(&self) -> Vec<String> {
        let Ok(items) = fs::read_dir(&self.library) else {
            return vec![];
        };
        let mut names: Vec<_> = items
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|s| valid(s) && self.revision(s).is_ok())
            .collect();
        names.sort();
        names
    }
    // A real workshop revision can predate Steam Siding or a High Line
    // template. The menu offers both sources explicitly. The command line
    // favours the author's pair while the original reserved names stay stock.
    pub fn prefers_saved(&self, name: &str) -> bool {
        !ROOMS.iter().any(|&(id, _)| id == name)
            || (!LEGACY.contains(&name) && self.revision(name).is_ok())
    }
    fn revision(&self, name: &str) -> Result<Revision, String> {
        if !valid(name) {
            return Err("Invalid pair name".into());
        }
        let p = self.library.join(name);
        directory(&p)?;
        let marker = bytes(&p.join("CURRENT"))?;
        let version = std::str::from_utf8(&marker)
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .filter(|v| *v > 0)
            .ok_or("Bad revision pointer")?;
        Ok(Revision {
            name: name.into(),
            version,
        })
    }
    pub fn load(&self, name: &str, saved: bool) -> Result<(Pair, Option<Revision>), String> {
        if !valid(name) {
            return Err("Invalid station name".into());
        }
        let rev = if saved {
            Some(self.revision(name)?)
        } else {
            None
        };
        let base = if let Some(r) = &rev {
            self.library
                .join(name)
                .join(format!("v{:06}", r.version))
                .join("assets")
        } else {
            self.assets.clone()
        };
        let map = bytes(&base.join("maps").join(format!("{name}.json")))?;
        let data = bytes(&base.join("encounters").join(format!("{name}.json")))?;
        let geometry = checked_geometry(serde_json::from_slice(&map).map_err(|e| e.to_string())?)?;
        let sheet: Sheet = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        if sheet.map != name
            || !sheet.valid_version()
            || sheet.gates.len() > 2
            || sheet
                .actors
                .iter()
                .any(|a| a.wake.is_some_and(|j| j >= sheet.gates.len()))
        {
            return Err(
                "Invalid encounter version, lineup, colours, vent, name or wake link".into(),
            );
        }
        Ok((Pair { geometry, sheet }, rev))
    }
    fn write_pair(root: &Path, pair: &Pair, name: &str) -> Result<(), String> {
        let mut sheet = pair.sheet.clone();
        sheet.map = name.into();
        let assets = root.join("assets");
        for (dir, data) in [
            ("maps", serde_json::to_vec_pretty(&pair.geometry)),
            ("encounters", serde_json::to_vec_pretty(&sheet)),
        ] {
            let target = assets.join(dir);
            fs::create_dir_all(&target).map_err(err)?;
            let mut json = data.map_err(|e| e.to_string())?;
            json.push(b'\n');
            write(&target.join(format!("{name}.json")), &json)?;
            sync_dir(&target)?;
        }
        sync_dir(&assets)?;
        sync_dir(root)
    }
    fn stage(&self, root: &Path, pair: &Pair, name: &str) -> Result<(), String> {
        if !pair.sheet.valid_version() {
            return Err("Check sheet version, lineup, colours and vent.".into());
        }
        Self::write_pair(root, pair, name)?;
        self.validate(root, name)
    }
    fn command(&self, root: &Path) -> Result<Command, String> {
        let game = self.game.as_ref().ok_or(
            "Set JADE_NIGHTFALL_GAME to the Nightfall executable or place jade beside Jade-ed",
        )?;
        let game = fs::canonicalize(game).map_err(|e| format!("Nightfall executable: {e}"))?;
        let mut cmd = Command::new(game);
        let asset_root = std::env::var_os("JADE_NIGHTFALL_ASSET_ROOT")
            .map(PathBuf::from)
            .unwrap_or(self.assets.parent().ok_or("Missing asset root")?.to_owned());
        cmd.current_dir(root).env("BEVY_ASSET_ROOT", asset_root);
        Ok(cmd)
    }
    fn validate(&self, root: &Path, name: &str) -> Result<(), String> {
        let o = self
            .command(root)?
            .args(["--check-encounter", name])
            .output()
            .map_err(err)?;
        if o.status.success() {
            Ok(())
        } else {
            let msg = String::from_utf8_lossy(&o.stderr);
            Err(format!(
                "Game validation: {}",
                msg.trim().chars().take(360).collect::<String>()
            ))
        }
    }
    pub fn check(&self, pair: &Pair) -> Result<(), String> {
        self.prepare()?;
        let scratch = Scratch::make(&self.library)?;
        self.stage(&scratch.0, pair, "preview")
    }
    pub fn save(
        &self,
        pair: &Pair,
        name: &str,
        loaded: Option<&Revision>,
    ) -> Result<Revision, SaveFailure> {
        if !valid(name)
            || LEGACY.contains(&name)
            || self
                .assets
                .join("maps")
                .join(format!("{name}.json"))
                .exists()
        {
            return Err(SaveFailure::Name);
        }
        self.prepare()?;
        let path = self.library.join(".lock");
        if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
            return Err(SaveFailure::Lock);
        }
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|_| SaveFailure::Lock)?;
        lock.try_lock().map_err(|error| match error {
            std::fs::TryLockError::WouldBlock => SaveFailure::Busy,
            std::fs::TryLockError::Error(_) => SaveFailure::Lock,
        })?;
        let _guard = SaveLock(lock);
        let dst = self.library.join(name);
        let exists = dst.try_exists().map_err(err)?;
        let current = if exists {
            Some(self.revision(name)?)
        } else {
            None
        };
        if exists && loaded != current.as_ref() {
            return Err(SaveFailure::Conflict);
        }
        if !exists && loaded.is_some_and(|r| r.name == name) {
            return Err(SaveFailure::Moved);
        }
        let scratch = Scratch::make(&self.library)?;
        let mut version = current.as_ref().map_or(1, |r| r.version.saturating_add(1));
        while dst
            .join(format!("v{version:06}"))
            .try_exists()
            .map_err(err)?
        {
            version = version
                .checked_add(1)
                .ok_or_else(|| "Too many revisions".to_owned())?;
        }
        let leaf = format!("v{version:06}");
        let staged = scratch.0.join(&leaf);
        if !pair.sheet.valid_version() {
            return Err(SaveFailure::Validation(
                "Check sheet version, lineup, colours and vent.".into(),
            ));
        }
        Self::write_pair(&staged, pair, name)?;
        self.validate(&staged, name)
            .map_err(SaveFailure::Validation)?;
        let marker = scratch.0.join("CURRENT");
        write(&marker, format!("{version}\n").as_bytes())?;
        sync_dir(&scratch.0)?;
        if exists {
            fs::rename(staged, dst.join(&leaf)).map_err(err)?;
            sync_dir(&dst)?;
            fs::rename(marker, dst.join("CURRENT")).map_err(err)?;
            sync_dir(&dst)?;
        } else {
            fs::rename(&scratch.0, &dst).map_err(err)?;
            sync_dir(&self.library)?;
        }
        Ok(Revision {
            name: name.into(),
            version,
        })
    }
    pub fn launch(&self, pair: &Pair, name: &str) -> Result<Preview, String> {
        self.prepare()?;
        let temp = Scratch::make(&self.library)?;
        if !valid(name) {
            return Err("Invalid playtest name".into());
        }
        // Even a pre-existing, identically named workshop revision is a
        // single encounter. Never opt it into the game's stock crew sequence.
        let name = if ROOMS[HIGH_LINE_START..].iter().any(|&(id, _)| id == name) {
            "preview"
        } else {
            name
        };
        self.stage(&temp.0, pair, name)?;
        let child = self
            .command(&temp.0)?
            .args(["--nightfall", name])
            .spawn()
            .map_err(err)?;
        Ok(Preview { child, _root: temp })
    }
}
pub(super) struct Preview {
    child: Child,
    _root: Scratch,
}
impl Preview {
    pub fn finished(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(Some(s)) => Some(format!("Playtest finished ({s})")),
            Err(e) => Some(e.to_string()),
            Ok(None) => None,
        }
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
