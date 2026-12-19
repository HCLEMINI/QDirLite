use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::GetLongPathNameW;
use windows::Win32::UI::Shell::{ILFree, SHParseDisplayName};

use crate::listing::{is_this_pc, THIS_PC};
use crate::util::{desktop_dir, downloads_dir, home_dir, to_wide};

const PC_ROOT_BYTES: &str =
    "%14%00%1F%50%E0%4F%D0%20%EA%3A%69%10%A2%D8%08%00%2B%30%30%9D";

pub struct QdrParsed {
    pub panes: [Vec<PathBuf>; 2],
    pub active: [usize; 2],
}

fn long_path_of(p: &Path) -> PathBuf {
    let w = to_wide(&p.to_string_lossy());
    let mut buf = [0u16; 1024];
    let n = unsafe { GetLongPathNameW(PCWSTR(w.as_ptr()), Some(&mut buf)) } as usize;
    if n > 0 && n < buf.len() {
        PathBuf::from(String::from_utf16_lossy(&buf[..n]))
    } else {
        p.to_path_buf()
    }
}

/// Q-Dir 把 shell PIDL 存成百分号编码的字节串。这里手工解析 PIDL 里的
/// 驱动器项与文件项，避免 SHGetPathFromIDListW 在 Q-Dir 序列化 PIDL 上不稳定。
fn qdr_bytes_to_target(bytes: &[u8]) -> Option<PathBuf> {
    const PC_GUID: [u8; 16] = [
        0xE0, 0x4F, 0xD0, 0x20, 0xEA, 0x3A, 0x69, 0x10, 0xA2, 0xD8, 0x08, 0x00, 0x2B, 0x30, 0x30,
        0x9D,
    ];
    // 桌面目录被重定向到其他盘时，由 Shell 解析出的 PIDL 根项 GUID 不是
    // “此电脑”，而是桌面根；它后面的条目相对于桌面目录，这里同样手工展开。
    const DESKTOP_GUID: [u8; 16] = [
        0x3A, 0xCC, 0xBF, 0xB4, 0x2C, 0xDB, 0x4C, 0x42, 0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87,
        0xC6, 0x41,
    ];
    // FOLDERID_Downloads（下载文件夹被重定向时，Shell 解析出的根项 GUID）。
    const DOWNLOADS_GUID: [u8; 16] = [
        0x05, 0x39, 0x8E, 0x08, 0x23, 0x03, 0x02, 0x4B, 0x98, 0x26, 0x5D, 0x99, 0x42, 0x8E,
        0x11, 0x5F,
    ];
    let mut cur = String::new();
    let mut off = 0usize;
    let mut saw_item = false;
    let mut pc_root = false;
    while off + 2 <= bytes.len() {
        let cb = u16::from_le_bytes([bytes[off], bytes[off + 1]]) as usize;
        if cb == 0 {
            break;
        }
        if cb < 3 || (cb < 14 && bytes[off + 2] != 0x1F) || off + cb > bytes.len() {
            return None;
        }
        let item = &bytes[off..off + cb];
        let ty = item[2];
        match ty {
            0x1F => {
                if item.len() >= 20 {
                    if item[4..20] == PC_GUID {
                        pc_root = true;
                    } else if item[4..20] == DESKTOP_GUID {
                        cur = desktop_dir().to_string_lossy().into_owned();
                    } else if item[4..20] == DOWNLOADS_GUID {
                        cur = downloads_dir().to_string_lossy().into_owned();
                    }
                }
            }
            0x2F | 0x2E => {
                pc_root = false;
                let s = &item[3..];
                let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
                let drive = String::from_utf8_lossy(&s[..end]).into_owned();
                if drive.is_empty() {
                    return None;
                }
                cur = drive;
            }
            0x31 | 0x35 => {
                if item.len() <= 14 || cur.is_empty() {
                    return None;
                }
                let data = &item[14..];
                let name = if ty == 0x35 {
                    let mut units = Vec::new();
                    let mut i = 0;
                    while i + 1 < data.len() {
                        let u = u16::from_le_bytes([data[i], data[i + 1]]);
                        if u == 0 {
                            break;
                        }
                        units.push(u);
                        i += 2;
                    }
                    String::from_utf16_lossy(&units)
                } else {
                    let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
                    String::from_utf8_lossy(&data[..end]).into_owned()
                };
                if name.is_empty() {
                    return None;
                }
                if !cur.ends_with('\\') {
                    cur.push('\\');
                }
                cur.push_str(&name);
            }
            _ => return None,
        }
        saw_item = true;
        off += cb;
    }
    if !saw_item {
        return None;
    }
    if cur.is_empty() {
        return if pc_root {
            Some(PathBuf::from(THIS_PC))
        } else {
            None
        };
    }
    let p = long_path_of(Path::new(&cur));
    if p.is_dir() {
        Some(p)
    } else {
        None
    }
}

fn decode_qdr_bytes(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let u: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u)
    } else if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        let u: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u)
    } else {
        let b = if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
            &bytes[3..]
        } else {
            bytes
        };
        String::from_utf8_lossy(b).into_owned()
    }
}

fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    let hex = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(x), Some(y)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((x << 4) | y);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

fn decode_qdr_path(value: &str) -> Option<PathBuf> {
    let v = value.trim().trim_matches('"');
    if v.is_empty() {
        return None;
    }
    if v.starts_with('%') {
        let bytes = percent_decode(v);
        if bytes.len() < 4 {
            return None;
        }
        return qdr_bytes_to_target(&bytes);
    }
    let low = v.to_ascii_lowercase();
    if low == "shell:desktop" {
        let p = home_dir().join("Desktop");
        return if p.is_dir() { Some(p) } else { None };
    }
    if low == "shell:usersfilesfolder" {
        let p = home_dir();
        return if p.is_dir() { Some(p) } else { None };
    }
    if low == "shell:windows" {
        let p = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        return Some(p);
    }
    if low == "shell:mycomputerfolder" || v.eq_ignore_ascii_case("此电脑") || low == "this pc" {
        return Some(PathBuf::from(THIS_PC));
    }
    if low.starts_with("shell:") {
        return None;
    }
    let p = PathBuf::from(v);
    if p.is_dir() {
        Some(p)
    } else {
        None
    }
}

pub fn parse_qdr(path: &Path) -> Option<QdrParsed> {
    let bytes = fs::read(path).ok()?;
    let text = decode_qdr_bytes(&bytes);
    let mut slots: [BTreeMap<u32, PathBuf>; 2] = [BTreeMap::new(), BTreeMap::new()];
    let mut base: [Option<PathBuf>; 2] = [None, None];
    let mut nav_slot: [Option<u32>; 2] = [None, None];
    for raw in text.lines() {
        let line = raw.trim_matches('\u{feff}').trim();
        if line.is_empty()
            || line.starts_with(';')
            || line.starts_with('[')
            || line.starts_with('#')
        {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key.starts_with("1_") || key.starts_with("2_") {
            let pane = if key.starts_with("1_") { 0 } else { 1 };
            if let Some(pos) = key.find("_NaviMap_cnt") {
                let mid = &key[2..pos];
                if let Ok(n) = mid.parse::<u32>() {
                    if nav_slot[pane].is_none() && val.parse::<u32>().unwrap_or(0) > 0 {
                        nav_slot[pane] = Some(n);
                    }
                }
            }
            continue;
        }
        let (pane, rest): (usize, &str) = if let Some(r) = key.strip_prefix("Folder1") {
            (0, r)
        } else if let Some(r) = key.strip_prefix("Folder2") {
            (1, r)
        } else if let Some(r) = key.strip_prefix("Dir1") {
            (0, r)
        } else if let Some(r) = key.strip_prefix("Dir2") {
            (1, r)
        } else {
            continue;
        };
        let target = decode_qdr_path(val);
        if rest.is_empty() {
            if let Some(t) = target {
                base[pane] = Some(t);
            }
        } else if let Some(num) = rest.strip_prefix('_') {
            if num.is_empty() || !num.bytes().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if let (Ok(n), Some(t)) = (num.parse::<u32>(), target) {
                slots[pane].insert(n, t);
            }
        }
    }
    let mut panes: [Vec<PathBuf>; 2] = [Vec::new(), Vec::new()];
    let mut active = [0usize, 0usize];
    for p in 0..2 {
        let mut ordered = slots[p].clone();
        if let Some(b) = base[p].take() {
            // 不带编号的 FolderN 放在第一个空槽位；其余编号槽位原样保留。
            let mut slot = 0u32;
            while ordered.contains_key(&slot) {
                slot += 1;
            }
            ordered.insert(slot, b);
        }
        if ordered.is_empty() {
            continue;
        }
        let want_slot = nav_slot[p];
        let mut pos = 0usize;
        let mut active_pos = 0usize;
        for (slot, target) in &ordered {
            if Some(*slot) == want_slot {
                active_pos = pos;
            }
            panes[p].push(target.clone());
            pos += 1;
        }
        active[p] = active_pos;
    }
    if panes[0].is_empty() && panes[1].is_empty() {
        None
    } else {
        Some(QdrParsed { panes, active })
    }
}

/// 把普通目录编码成 Q-Dir 能识别的百分号 PIDL 值。
pub fn encode_target(path: &Path) -> Option<String> {
    if is_this_pc(path) {
        return Some(PC_ROOT_BYTES.to_string());
    }
    let s = path.to_string_lossy();
    let w = to_wide(&s);
    let mut pidl: *mut windows::Win32::UI::Shell::Common::ITEMIDLIST = std::ptr::null_mut();
    unsafe {
        SHParseDisplayName(
            PCWSTR(w.as_ptr()),
            None::<&windows::Win32::System::Com::IBindCtx>,
            &mut pidl,
            0,
            None,
        )
        .ok()?;
    }
    if pidl.is_null() {
        return None;
    }
    let mut out = String::new();
    unsafe {
        let mut p = pidl as *const u8;
        loop {
            let cb = u16::from_le_bytes([*p, *p.add(1)]) as usize;
            if cb == 0 {
                break;
            }
            for i in 0..cb {
                out.push_str(&format!("%{:02X}", *p.add(i)));
            }
            p = p.add(cb);
        }
        ILFree(Some(pidl as *const windows::Win32::UI::Shell::Common::ITEMIDLIST));
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// 以 Q-Dir 12.28 的 `FolderN` PIDL 格式写出 `.qdr`（UTF-16LE + BOM）。
/// 每栏把当前标签放在无编号的 `FolderN` 键里，其余标签按顺序放在 `FolderN_1...`。
pub fn write_qdr(
    path: &Path,
    panes: &[Vec<PathBuf>; 2],
    active: [usize; 2],
) -> Result<(), String> {
    let mut text = String::new();
    text.push_str("Q-Dir Version=12.28\r\n");
    text.push_str("ViewMode=3\r\n");
    for p in 0..2 {
        let tabs = &panes[p];
        if tabs.is_empty() {
            continue;
        }
        let act = active[p].min(tabs.len() - 1);
        let mut ordered: Vec<&PathBuf> = Vec::with_capacity(tabs.len());
        ordered.push(&tabs[act]);
        for (i, t) in tabs.iter().enumerate() {
            if i != act {
                ordered.push(t);
            }
        }
        for (i, t) in ordered.iter().enumerate() {
            let val = encode_target(t)
                .ok_or_else(|| format!("无法把路径转换成 Q-Dir 格式：{}", t.display()))?;
            if i == 0 {
                text.push_str(&format!("Folder{}={}\r\n", p + 1, val));
            } else {
                text.push_str(&format!("Folder{}_{}={}\r\n", p + 1, i, val));
            }
        }
    }
    text.push_str("SP0=5000\r\nSP1=5000\r\nSP2=0\r\nSPT=2000\r\n");
    let mut bytes = Vec::with_capacity(2 + text.len() * 2);
    bytes.push(0xFF);
    bytes.push(0xFE);
    for u in text.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    fs::write(path, bytes).map_err(|e| format!("写入失败：{}", e))
}

// ---------------------------------------------------------------------------
// 应用自己的状态文件（与原生版 / Q-Dir 的状态分开，避免互相覆盖）
// ---------------------------------------------------------------------------

pub struct SavedState {
    pub tabs: [Vec<PathBuf>; 2],
    pub active: [usize; 2],
    pub show_hidden: bool,
    pub split: f32,
}

pub fn state_path() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(home_dir)
        .join("QDirLiteWindUI")
        .join("state.txt")
}

pub fn legacy_state_path() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(home_dir)
        .join("QDirLite")
        .join("state.txt")
}

pub fn save_state(tabs: &[Vec<PathBuf>; 2], active: [usize; 2], show_hidden: bool, split: f32) {
    let mut text = String::new();
    text.push_str(&format!("hidden={}\n", if show_hidden { 1 } else { 0 }));
    text.push_str(&format!("split={:.4}\n", split));
    for p in 0..2 {
        text.push_str(&format!("active{}={}\n", p, active[p]));
        for t in &tabs[p] {
            text.push_str(&format!("tab{}={}\n", p, t.to_string_lossy()));
        }
    }
    let path = state_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, text);
}

pub fn load_state_file(path: &Path) -> Option<SavedState> {
    let text = fs::read_to_string(path).ok()?;
    let mut tabs: [Vec<PathBuf>; 2] = [Vec::new(), Vec::new()];
    let mut active = [0usize, 0usize];
    let mut show_hidden = false;
    let mut split = 0.5f32;
    for line in text.lines() {
        let Some((k, v)) = line.trim().split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k.trim() {
            "hidden" => show_hidden = v == "1" || v.eq_ignore_ascii_case("true"),
            "split" => split = v.parse::<f32>().unwrap_or(0.5).clamp(0.25, 0.75),
            "active0" => active[0] = v.parse().unwrap_or(0),
            "active1" => active[1] = v.parse().unwrap_or(0),
            "tab0" => {
                if !v.is_empty() {
                    tabs[0].push(PathBuf::from(v));
                }
            }
            "tab1" => {
                if !v.is_empty() {
                    tabs[1].push(PathBuf::from(v));
                }
            }
            _ => {}
        }
    }
    if tabs[0].is_empty() && tabs[1].is_empty() {
        return None;
    }
    for p in 0..2 {
        if !tabs[p].is_empty() {
            active[p] = active[p].min(tabs[p].len() - 1);
        } else {
            active[p] = 0;
        }
    }
    Some(SavedState {
        tabs,
        active,
        show_hidden,
        split,
    })
}

pub fn default_qdr_path() -> PathBuf {
    if let Some(p) = std::env::var_os("QDIRLITE_DEFAULT_QDR") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    home_dir().join("Documents").join("QDirLite.qdr")
}

pub fn default_save_name() -> String {
    "QDirLite.qdr".to_string()
}

pub fn save_dialog_dir() -> PathBuf {
    desktop_dir()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard};

    // SHParseDisplayName 走 Shell COM，测试线程里并发首次调用会触发 Shell 初始化竞争；
    // 串行化并给每个测试线程初始化 STA。
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn test_guard() -> MutexGuard<'static, ()> {
        let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            );
        }
        guard
    }

    #[test]
    fn export_roundtrip() {
        let _guard = test_guard();
        let out = std::env::temp_dir().join("qdir_lite_windui_roundtrip_test.qdr");
        let win = PathBuf::from(r"C:\Windows");
        let sys32 = win.join("System32");
        let panes = [
            vec![PathBuf::from(THIS_PC), win.clone()],
            vec![PathBuf::from(r"C:\"), sys32.clone()],
        ];
        write_qdr(&out, &panes, [1, 1]).expect("write qdr");
        let again = parse_qdr(&out).expect("reparse exported qdr");
        // 导出时活动标签位于 FolderN（槽 0），其余标签在 FolderN_1...；重新解析后活动槽为 0。
        assert_eq!(again.panes[0], vec![win.clone(), PathBuf::from(THIS_PC)]);
        assert_eq!(again.panes[1], vec![sys32.clone(), PathBuf::from(r"C:\")]);
        assert_eq!(again.active, [0, 0]);
        assert_eq!(again.panes[0][again.active[0]], panes[0][1]);
        assert_eq!(again.panes[1][again.active[1]], panes[1][1]);
    }

    #[test]
    fn export_this_pc_and_roundtrip() {
        let _guard = test_guard();
        let out = std::env::temp_dir().join("qdir_lite_windui_thispc_test.qdr");
        let panes = [
            vec![PathBuf::from(THIS_PC), PathBuf::from(r"C:\")],
            vec![PathBuf::from(r"C:\Windows"), PathBuf::from(THIS_PC)],
        ];
        write_qdr(&out, &panes, [1, 0]).expect("write thispc qdr");
        let again = parse_qdr(&out).expect("reparse thispc qdr");
        // 导出时活动标签位于 FolderN（槽 0），其余标签在 FolderN_1...；重新解析后活动槽为 0。
        assert_eq!(again.panes[0], vec![PathBuf::from(r"C:\"), PathBuf::from(THIS_PC)]);
        assert_eq!(
            again.panes[1],
            vec![PathBuf::from(r"C:\Windows"), PathBuf::from(THIS_PC)]
        );
        assert_eq!(again.active, [0, 0]);
        assert_eq!(again.panes[0][again.active[0]], panes[0][1]);
        assert_eq!(again.panes[1][again.active[1]], panes[1][0]);
    }
}