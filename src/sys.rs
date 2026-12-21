use std::ffi::OsString;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HANDLE};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::Shell::{
    SHFileOperationW, SHObjectProperties, ShellExecuteW, SHFILEOPSTRUCTW, SHOP_FILEPATH,
};

const AUTOSTART_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const AUTOSTART_VALUE: &str = "QDirLite";

fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// 用系统默认程序打开文件。
pub fn open_with_shell(path: &Path) -> Result<(), String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let op: Vec<u16> = "open\0".encode_utf16().collect();
    let r = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(op.as_ptr()),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    if r.0 as isize <= 32 {
        Err("系统无法打开此文件".to_string())
    } else {
        Ok(())
    }
}

/// 在资源管理器中打开目录；对文件则打开其所在目录并选中该文件。
pub fn reveal_in_explorer(path: &Path, is_dir_or_drive: bool) -> Result<(), String> {
    let mut command = Command::new("explorer.exe");
    let mut arg = OsString::new();
    if is_dir_or_drive {
        arg.push("\"");
        arg.push(path.as_os_str());
        arg.push("\"");
    } else {
        arg.push("/select,\"");
        arg.push(path.as_os_str());
        arg.push("\"");
    }
    command.raw_arg(arg);
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开资源管理器：{}", e))
}

/// 打开系统文件/文件夹属性对话框。
pub fn show_properties(path: &Path) -> Result<(), String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let ok = unsafe {
        SHObjectProperties(
            None,
            SHOP_FILEPATH,
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
        )
    };
    if ok.as_bool() {
        Ok(())
    } else {
        Err("无法打开属性窗口".to_string())
    }
}

fn autostart_command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取程序路径：{}", e))?;
    Ok(format!("\"{}\"", exe.display()))
}

fn same_autostart_command(a: &str, b: &str) -> bool {
    let normalize = |s: &str| {
        s.trim()
            .trim_matches('"')
            .replace('/', "\\")
            .to_ascii_lowercase()
    };
    normalize(a) == normalize(b)
}

fn query_autostart_value() -> Result<Option<String>, String> {
    let subkey = to_wide_nul(AUTOSTART_KEY);
    let mut hkey = HKEY::default();
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if rc == ERROR_FILE_NOT_FOUND || rc != ERROR_SUCCESS {
        return Ok(None);
    }

    let name = to_wide_nul(AUTOSTART_VALUE);
    let mut value_type = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut size),
        )
    };
    if rc != ERROR_SUCCESS || value_type != REG_SZ || size == 0 {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return Ok(None);
    }

    let mut buf = vec![0u8; size as usize];
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if rc != ERROR_SUCCESS || value_type != REG_SZ {
        return Ok(None);
    }

    let units: Vec<u16> = buf
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    let value = String::from_utf16_lossy(&units)
        .trim_end_matches('\0')
        .to_string();
    Ok(Some(value))
}

/// 当前用户是否已通过注册表 Run 项开启 QDirLite 开机自启动。
pub fn is_autostart_enabled() -> bool {
    let Ok(expected) = autostart_command() else {
        return false;
    };
    query_autostart_value()
        .ok()
        .flatten()
        .map(|value| same_autostart_command(&value, &expected))
        .unwrap_or(false)
}

/// 开启或关闭当前用户的开机自启动（HKCU\Software\Microsoft\Windows\CurrentVersion\Run）。
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let subkey = to_wide_nul(AUTOSTART_KEY);
    let name = to_wide_nul(AUTOSTART_VALUE);
    let mut hkey = HKEY::default();

    if enabled {
        let command = autostart_command()?;
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | KEY_QUERY_VALUE,
                None,
                &mut hkey,
                None,
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(format!("无法打开开机启动注册表项（错误码 {}）", rc.0));
        }
        let data: Vec<u8> = command
            .encode_utf16()
            .chain(Some(0))
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let rc = unsafe {
            RegSetValueExW(
                hkey,
                PCWSTR(name.as_ptr()),
                Some(0),
                REG_SZ,
                Some(data.as_slice()),
            )
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if rc != ERROR_SUCCESS {
            return Err(format!("写入开机启动项失败（错误码 {}）", rc.0));
        }
        Ok(())
    } else {
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                KEY_SET_VALUE,
                &mut hkey,
            )
        };
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        if rc != ERROR_SUCCESS {
            return Err(format!("无法打开开机启动注册表项（错误码 {}）", rc.0));
        }
        let rc = unsafe { RegDeleteValueW(hkey, PCWSTR(name.as_ptr())) };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if rc != ERROR_SUCCESS && rc != ERROR_FILE_NOT_FOUND {
            return Err(format!("删除开机启动项失败（错误码 {}）", rc.0));
        }
        Ok(())
    }
}

/// 放入回收站（可撤销），不弹确认框。
pub fn recycle_path(path: &Path) -> Result<(), String> {
    // SHFileOperationW 要求路径以双 NUL 结尾。
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.push(0);
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: 3, // FO_DELETE
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: 0x0040 | 0x0010 | 0x0004 | 0x0400, // ALLOWUNDO | NOCONFIRMATION | SILENT | NOERRORUI
        ..Default::default()
    };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc != 0 {
        Err(format!("放入回收站失败（错误码 {}）", rc))
    } else if op.fAnyOperationsAborted.as_bool() {
        Err("操作已取消".to_string())
    } else {
        Ok(())
    }
}

/// 当前进程私有提交内存（PrivateUsage），单位 MB。
pub fn private_mb() -> f64 {
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(
            HANDLE(GetCurrentProcess().0),
            &mut pmc,
            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
        .is_ok()
        {
            pmc.PagefileUsage as f64 / 1024.0 / 1024.0
        } else {
            0.0
        }
    }
}