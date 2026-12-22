use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use windows::Win32::System::SystemInformation::GetLocalTime;

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 大小写不敏感的自然排序：数字段按数值比较。
pub fn cmp_natural(a: &str, b: &str) -> Ordering {
    let a: Vec<char> = a.chars().flat_map(|c| c.to_lowercase()).collect();
    let b: Vec<char> = b.chars().flat_map(|c| c.to_lowercase()).collect();
    let (mut i, mut j) = (0usize, 0usize);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let si = i;
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            let sj = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let na: String = a[si..i].iter().collect();
            let nb: String = b[sj..j].iter().collect();
            let ta = na.trim_start_matches('0');
            let tb = nb.trim_start_matches('0');
            match ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)) {
                Ordering::Equal => {}
                o => return o,
            }
        } else {
            match a[i].cmp(&b[j]) {
                Ordering::Equal => {
                    i += 1;
                    j += 1;
                }
                o => return o,
            }
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

pub fn fmt_size(n: u64) -> String {
    const K: f64 = 1024.0;
    let f = n as f64;
    if n < 1024 {
        format!("{} B", n)
    } else if f < K * K {
        format!("{:.1} KB", f / K)
    } else if f < K * K * K {
        format!("{:.1} MB", f / (K * K))
    } else if f < K * K * K * K {
        format!("{:.2} GB", f / (K * K * K))
    } else {
        format!("{:.2} TB", f / (K * K * K * K))
    }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 本地时区相对 UTC 的秒数（按 15 分钟取整）。
pub fn local_offset_secs() -> i64 {
    unsafe {
        let st = GetLocalTime();
        let local_as_utc = days_from_civil(st.wYear as i64, st.wMonth as i64, st.wDay as i64)
            * 86400
            + st.wHour as i64 * 3600
            + st.wMinute as i64 * 60
            + st.wSecond as i64;
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let off = local_as_utc - now;
        ((off + 450) / 900) * 900
    }
}

pub fn fmt_time(t: SystemTime, offset_secs: i64) -> String {
    let secs = match t.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    };
    let secs = secs + offset_secs;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60
    )
}

/// Strip the `\\?\` verbatim prefix that `canonicalize` adds on Windows.
pub fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy().into_owned();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{}", rest))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p
    }
}

/// 返回用于「复制路径」的完整路径文本，以及用于「复制所在目录」的父目录文本。
/// 驱动器根目录没有父目录，第二项返回 `None`。
pub fn path_texts(path: &Path) -> (String, Option<String>) {
    let full = path.to_string_lossy().into_owned();
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_string_lossy().into_owned());
    (full, parent)
}

pub fn copy_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    let md = std::fs::symlink_metadata(src)?;
    if md.is_dir() {
        std::fs::create_dir_all(dst)?;
        for ent in std::fs::read_dir(src)? {
            let ent = ent?;
            copy_recursive(&ent.path(), &dst.join(ent.file_name()))?;
        }
    } else {
        if let Some(par) = dst.parent() {
            std::fs::create_dir_all(par)?;
        }
        std::fs::copy(src, dst)?;
    }
    Ok(())
}

pub fn move_path(src: &Path, dst: &Path) -> std::io::Result<()> {
    match std::fs::rename(src, dst) {
        Ok(_) => Ok(()),
        Err(_) => {
            copy_recursive(src, dst)?;
            remove_path(src)
        }
    }
}

pub fn remove_path(p: &Path) -> std::io::Result<()> {
    if p.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"))
}

/// 读取 Shell Known Folder 的真实文件系统路径（支持用户把桌面/下载重定向到别的盘）。
pub fn known_folder(rfid: *const windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let pw = SHGetKnownFolderPath(rfid, KF_FLAG_DEFAULT, None).ok()?;
        let s = pw.to_string().ok();
        CoTaskMemFree(Some(pw.0 as *const _));
        let s = s?;
        if s.is_empty() {
            None
        } else {
            Some(PathBuf::from(s))
        }
    }
}

pub fn desktop_dir() -> PathBuf {
    if let Some(p) = known_folder(&windows::Win32::UI::Shell::FOLDERID_Desktop) {
        if p.is_dir() {
            return p;
        }
    }
    let p = home_dir().join("Desktop");
    if p.is_dir() {
        p
    } else {
        home_dir()
    }
}

pub fn downloads_dir() -> PathBuf {
    if let Some(p) = known_folder(&windows::Win32::UI::Shell::FOLDERID_Downloads) {
        if p.is_dir() {
            return p;
        }
    }
    let p = home_dir().join("Downloads");
    if p.is_dir() {
        p
    } else {
        home_dir()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_texts_file() {
        let (full, parent) = path_texts(Path::new(r"C:\Windows\System32\notepad.exe"));
        assert_eq!(full, r"C:\Windows\System32\notepad.exe");
        assert_eq!(parent.as_deref(), Some(r"C:\Windows\System32"));
    }

    #[test]
    fn path_texts_folder_and_roots() {
        let (full, parent) = path_texts(Path::new(r"C:\Windows\System32"));
        assert_eq!(full, r"C:\Windows\System32");
        assert_eq!(parent.as_deref(), Some(r"C:\Windows"));

        let (_, parent) = path_texts(Path::new(r"C:\Windows"));
        assert_eq!(parent.as_deref(), Some(r"C:\"));

        let (full, parent) = path_texts(Path::new(r"C:\"));
        assert_eq!(full, r"C:\");
        assert_eq!(parent, None);
    }
}