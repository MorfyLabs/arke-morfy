//! What the bar lists of the user's things: the newest downloads, and the programs and files its
//! Start menu searches.

use std::os::windows::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music,
    FOLDERID_Pictures, FOLDERID_Videos, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
    SHCreateItemFromParsingName, SHGetKnownFolderPath, SIGDN, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING,
};
use windows::core::{GUID, w};

/// Hidden and system files are nothing a user looks for.
const UNSEEN: u32 = 0x2 | 0x4;
/// How deep the search looks into each folder, and how many files it lists at most.
const DEPTH: u32 = 5;
const MOST: usize = 40_000;

/// A program the Start menu can open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// Its name, as Windows shows it.
    pub name: String,
    /// What starts it.
    pub path: PathBuf,
}

fn known(id: &GUID) -> Option<PathBuf> {
    // SAFETY: a constant ID; the text returned is freed below.
    let found = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: a NUL-terminated string the system made.
    let path = unsafe { found.to_string() }.ok().map(PathBuf::from);
    // SAFETY: allocated by the call above.
    unsafe { CoTaskMemFree(Some(found.0.cast_const().cast())) };
    path
}

/// The user's Downloads folder.
#[must_use]
pub fn downloads() -> Option<PathBuf> {
    known(&FOLDERID_Downloads)
}

/// A download still on its way, and what Windows keeps of a folder's looks.
fn passing(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".crdownload", ".part", ".tmp", ".partial", "desktop.ini"]
        .iter()
        .any(|end| name.ends_with(end))
}

/// The `count` files and folders of `folder` changed last, the newest first. Background thread.
#[must_use]
pub fn newest(folder: &Path, count: usize) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let data = entry.metadata().ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if data.file_attributes() & UNSEEN != 0 || passing(&name) {
                return None;
            }
            Some((data.modified().ok()?, entry.path()))
        })
        .collect();
    found.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
    found
        .into_iter()
        .take(count)
        .map(|(_, path)| path)
        .collect()
}

fn walk(folder: &Path, depth: u32, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if found.len() >= MOST {
            return;
        }
        let Ok(data) = entry.metadata() else {
            continue;
        };
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Programmers' folders hold more files than all the rest, none of them looked for here.
        if data.file_attributes() & UNSEEN != 0
            || name.starts_with('.')
            || name == "node_modules"
            || name == "target"
            || passing(&name)
        {
            continue;
        }
        let path = entry.path();
        if data.is_dir() && depth > 0 {
            walk(&path, depth - 1, found);
        }
        found.push(path);
    }
}

/// The files and folders in the user's own folders, for the search. Background thread; reading
/// the names downloads nothing from a cloud folder.
#[must_use]
pub fn files() -> Vec<PathBuf> {
    let mut found = Vec::new();
    for id in [
        &FOLDERID_Desktop,
        &FOLDERID_Downloads,
        &FOLDERID_Documents,
        &FOLDERID_Pictures,
        &FOLDERID_Videos,
        &FOLDERID_Music,
    ] {
        if let Some(folder) = known(id) {
            walk(&folder, DEPTH, &mut found);
        }
    }
    found
}

fn name_of(item: &IShellItem, kind: SIGDN) -> Option<String> {
    // SAFETY: the text returned is freed below.
    let text = unsafe { item.GetDisplayName(kind) }.ok()?;
    // SAFETY: a NUL-terminated string the system made.
    let name = unsafe { text.to_string() }.ok();
    // SAFETY: allocated by the call above.
    unsafe { CoTaskMemFree(Some(text.0.cast_const().cast())) };
    name
}

/// The programs Start lists, the Store's ones included. Background thread.
#[must_use]
pub fn programs() -> Vec<Program> {
    let Ok(_com) = crate::windows::fileops::Com::init() else {
        return Vec::new();
    };
    // SAFETY: COM is initialized; a constant name.
    let folder: windows::core::Result<IShellItem> =
        unsafe { SHCreateItemFromParsingName(w!("shell:AppsFolder"), None::<&IBindCtx>) };
    // SAFETY: asks the folder for its items.
    let Ok(items) = folder.and_then(|folder| unsafe {
        folder.BindToHandler::<_, IEnumShellItems>(None::<&IBindCtx>, &BHID_EnumItems)
    }) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    loop {
        let mut one = [None];
        // SAFETY: room for the one item asked for.
        if unsafe { items.Next(&mut one, None) }.is_err() {
            break;
        }
        let Some(item) = one[0].take() else {
            break;
        };
        let name = name_of(&item, SIGDN_NORMALDISPLAY);
        let id = name_of(&item, SIGDN_PARENTRELATIVEPARSING);
        if let (Some(name), Some(id)) = (name, id) {
            found.push(Program {
                name,
                path: PathBuf::from(format!(r"shell:AppsFolder\{id}")),
            });
        }
    }
    found
}
