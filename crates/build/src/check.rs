//! Finding names in layouts and animations that point at nothing.

use std::collections::HashSet;
use std::fmt;

use lytkit_archive::Darc;
use lytkit_format::animation::AnimTarget;
use lytkit_format::{Animation, Layout};

/// A broken reference or an unreadable file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Warning {
    /// Path of the file that holds the reference.
    pub path: String,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

/// Checks texture and font names, and the groups and panes of animations, across an archive.
pub fn check(darc: &Darc) -> Vec<Warning> {
    check_with(darc, &[])
}

/// Checks an archive as [`check`] does, and also looks for textures and fonts in the archives `shared`.
pub fn check_with(darc: &Darc, shared: &[&Darc]) -> Vec<Warning> {
    let mut warnings = Vec::new();
    let mut warn = |path: &str, message: String| {
        warnings.push(Warning {
            path: path.to_string(),
            message,
        });
    };
    let files = darc.files();
    let names: HashSet<String> = std::iter::once(&darc)
        .chain(shared)
        .flat_map(|d| d.files())
        // The files of a SARC hold their whole path as the name.
        .filter_map(|(path, _)| Some(path.rsplit('/').next()?.to_ascii_lowercase()))
        .collect();
    let found = |name: &str| names.contains(&name.to_ascii_lowercase());

    let mut panes = HashSet::new();
    let mut groups = HashSet::new();
    let mut animations = Vec::new();
    for (path, file) in &files {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".bclyt") || lower.ends_with(".bflyt") {
            let layout = match Layout::read(&file.data) {
                Ok(layout) => layout,
                Err(e) => {
                    warn(path, e.to_string());
                    continue;
                }
            };
            for name in layout.textures().iter().filter(|n| !found(n)) {
                warn(path, format!("texture `{name}` is not in the archive"));
            }
            // Names that start with `cbf_` are fonts of the system.
            let outside = |n: &&String| !found(n) && !n.to_ascii_lowercase().starts_with("cbf_");
            for name in layout.fonts().iter().filter(outside) {
                warn(path, format!("font `{name}` is not in the archive"));
            }
            panes.extend(layout.panes().map(|p| p.pane.name.to_string()));
            groups.extend(layout.group_names());
        } else if lower.ends_with(".bclan") || lower.ends_with(".bflan") {
            match Animation::read(&file.data) {
                Ok(animation) => animations.push((path, animation)),
                Err(e) => warn(path, e.to_string()),
            }
        }
    }

    for (path, animation) in animations {
        if let Some(tag) = animation.tag() {
            for group in &tag.groups {
                let name = group.name.to_string();
                if !groups.contains(&name) {
                    warn(path, format!("group `{name}` is not in any layout"));
                }
            }
        }
        let Some(info) = animation.info() else {
            continue;
        };
        for name in info.textures.iter().filter(|n| !found(n)) {
            warn(path, format!("texture `{name}` is not in the archive"));
        }
        for entry in info.entries.iter().filter(|e| e.target == AnimTarget::Pane) {
            let name = entry.name.to_string();
            if !panes.contains(&name) {
                warn(path, format!("pane `{name}` is not in any layout"));
            }
        }
    }
    warnings
}
