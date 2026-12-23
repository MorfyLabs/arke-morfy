//! What the user chose on the bar itself: the programs pinned or unpinned there and the order the
//! icons were dragged into. Kept in `bar.json`, next to Arke's settings.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Item, same_program};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Prefs {
    /// Pinned on the bar, over what the Windows taskbar has pinned.
    pub(super) added: Vec<Added>,
    /// Unpinned on the bar, by their picture's path.
    removed: Vec<PathBuf>,
    /// The pictures' paths, in the order the user put them.
    order: Vec<PathBuf>,
}

/// A program pinned on the bar.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Added {
    pub(super) name: String,
    pub(super) icon: PathBuf,
    /// What a click starts.
    pub(super) launch: PathBuf,
    #[serde(default)]
    pub(super) app: String,
}

fn file() -> Option<PathBuf> {
    crate::paths::roaming_file("bar.json")
}

impl Prefs {
    /// Background thread.
    pub(super) fn read() -> Self {
        file()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Background thread.
    pub(super) fn write(&self) {
        let Some(file) = file() else {
            return;
        };
        let written = serde_json::to_vec_pretty(self)
            .map_err(std::io::Error::other)
            .and_then(|bytes| {
                if let Some(folder) = file.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                std::fs::write(&file, bytes)
            });
        if let Err(err) = written {
            log::warn!("bar: its choices were not saved: {err}");
        }
    }

    /// Whether this program was unpinned here.
    pub(super) fn removes(&self, icon: &Path) -> bool {
        self.removed.iter().any(|p| same_program(p, icon))
    }

    pub(super) fn pin(&mut self, program: Added) {
        self.removed.retain(|p| !same_program(p, &program.icon));
        self.added.retain(|a| !same_program(&a.icon, &program.icon));
        self.added.push(program);
    }

    pub(super) fn unpin(&mut self, icon: &Path) {
        self.added.retain(|a| !same_program(&a.icon, icon));
        if !self.removes(icon) {
            self.removed.push(icon.to_path_buf());
        }
    }

    /// Takes the order the icons are in now; those not on the bar at the moment keep theirs
    /// after them.
    pub(super) fn remember(&mut self, mut shown: Vec<PathBuf>) {
        for old in std::mem::take(&mut self.order) {
            if !shown.iter().any(|p| same_program(p, &old)) {
                shown.push(old);
            }
        }
        self.order = shown;
    }

    /// Puts `items` in the user's order; those never dragged stay after, as they came.
    pub(super) fn arrange(&self, items: &mut [Item]) {
        items.sort_by_key(|item| {
            self.order
                .iter()
                .position(|p| same_program(p, &item.icon))
                .unwrap_or(usize::MAX)
        });
    }
}
