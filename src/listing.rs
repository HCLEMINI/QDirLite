use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::util::cmp_natural;

pub const THIS_PC: &str = "::ThisPC";
pub const ROW_H: i32 = 31;
pub const HEADER_H: i32 = 28;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_drive: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

impl Entry {
    pub fn type_label(&self) -> String {
        if self.is_drive {
            "驱动器".to_string()
        } else if self.is_dir {
            "文件夹".to_string()
        } else if let Some(ext) = self
            .path
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty())
        {
            format!("{} 文件", ext.to_uppercase())
        } else {
            "文件".to_string()
        }
    }
}

pub fn is_this_pc(path: &Path) -> bool {
    path.to_string_lossy().eq_ignore_ascii_case(THIS_PC)
}

fn is_hidden(meta: &std::fs::Metadata, name: &str) -> bool {
    (meta.file_attributes() & 0x2) != 0 || name.starts_with('.')
}

pub fn read_entries(target: &Path, show_hidden: bool) -> Result<Vec<Entry>, String> {
    if is_this_pc(target) {
        let mut out = Vec::new();
        for letter in b'C'..=b'Z' {
            let root = PathBuf::from(format!("{}:\\", letter as char));
            if !root.exists() {
                continue;
            }
            out.push(Entry {
                name: format!("本地磁盘 ({}:)", letter as char),
                path: root,
                is_dir: true,
                is_drive: true,
                size: 0,
                modified: None,
            });
        }
        return Ok(out);
    }
    let rd = std::fs::read_dir(target).map_err(|e| format!("{}", e))?;
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        let path = ent.path();
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !show_hidden && is_hidden(&meta, &name) {
            continue;
        }
        let is_dir = meta.is_dir();
        out.push(Entry {
            name,
            path,
            is_dir,
            is_drive: false,
            size: if is_dir { 0 } else { meta.len() },
            modified: meta.modified().ok(),
        });
    }
    Ok(out)
}

pub fn sort_entries(entries: &mut [Entry], col: usize, desc: bool) {
    entries.sort_by(|a, b| {
        // Folders always come before files, regardless of the sort direction.
        let head = b.is_dir.cmp(&a.is_dir);
        if head != std::cmp::Ordering::Equal {
            return head;
        }
        let ord = match col {
            1 => a.modified.cmp(&b.modified),
            2 => cmp_natural(&a.type_label(), &b.type_label())
                .then_with(|| cmp_natural(&a.name, &b.name)),
            3 => a.size.cmp(&b.size).then_with(|| cmp_natural(&a.name, &b.name)),
            _ => cmp_natural(&a.name, &b.name).then_with(|| a.path.cmp(&b.path)),
        };
        if desc {
            ord.reverse()
        } else {
            ord
        }
    });
}