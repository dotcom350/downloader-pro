//! Windows pieces the installer needs: known folders, the per-user registry,
//! shortcuts, the folder picker, and the system's language and theme.
//! Everything here is per-user (HKEY_CURRENT_USER, the user's own folders),
//! so no administrator rights are needed.

use std::path::{Path, PathBuf};

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::{Interface, HSTRING, PWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
        REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };
    use windows::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, FOLDERID_RoamingAppData, FileOpenDialog, IFileOpenDialog,
        IShellLinkW, SHGetKnownFolderPath, ShellLink, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, KF_FLAG_DEFAULT, SIGDN_FILESYSPATH,
    };

    fn com() {
        // SAFETY: initialising COM for this thread; repeated calls are harmless.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
    }

    pub fn known_folder(which: Folder) -> Option<PathBuf> {
        let id = match which {
            Folder::Desktop => &FOLDERID_Desktop,
            Folder::Programs => &FOLDERID_Programs,
            Folder::LocalAppData => &FOLDERID_LocalAppData,
            Folder::RoamingAppData => &FOLDERID_RoamingAppData,
        };
        // SAFETY: the returned string is freed with CoTaskMemFree after copying.
        unsafe {
            let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s.map(PathBuf::from)
        }
    }

    fn open_key(path: &str) -> Result<HKEY, String> {
        let mut key = HKEY::default();
        // SAFETY: valid strings; the key is closed by the caller.
        let rc = unsafe {
            RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), 0, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None)
        };
        if rc == ERROR_SUCCESS {
            Ok(key)
        } else {
            Err(format!("registry {path}: {rc:?}"))
        }
    }

    pub fn reg_write(path: &str, values: &[(&str, RegValue)]) -> Result<(), String> {
        let key = open_key(path)?;
        let mut result = Ok(());
        for (name, value) in values {
            let rc = match value {
                RegValue::Str(s) => {
                    let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
                    // SAFETY: the buffer is a NUL-terminated UTF-16 string.
                    unsafe {
                        RegSetValueExW(key, &HSTRING::from(*name), 0, REG_SZ, Some(std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2)))
                    }
                }
                RegValue::Dword(d) => {
                    // SAFETY: four bytes for a DWORD.
                    unsafe { RegSetValueExW(key, &HSTRING::from(*name), 0, REG_DWORD, Some(&d.to_le_bytes())) }
                }
            };
            if rc != ERROR_SUCCESS {
                result = Err(format!("registry value {name}: {rc:?}"));
                break;
            }
        }
        // SAFETY: closing the key opened above.
        unsafe {
            let _ = RegCloseKey(key);
        }
        result
    }

    pub fn reg_read_str(path: &str, name: &str) -> Option<String> {
        let mut buf = vec![0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        // SAFETY: the buffer and its byte length are passed together.
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(path),
                &HSTRING::from(name),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut len),
            )
        };
        if rc != ERROR_SUCCESS {
            return None;
        }
        let chars = (len as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..chars.min(buf.len())]))
    }

    pub fn reg_read_dword(path: &str, name: &str) -> Option<u32> {
        let mut data = 0u32;
        let mut len = 4u32;
        // SAFETY: a four-byte buffer for a DWORD.
        let rc = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut data as *mut u32 as *mut _), Some(&mut len))
        };
        (rc == ERROR_SUCCESS).then_some(data)
    }

    pub fn reg_delete_tree(path: &str) {
        // SAFETY: deleting a key under HKEY_CURRENT_USER by name.
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(path));
        }
    }

    pub fn reg_delete_value(path: &str, name: &str) {
        // SAFETY: deleting one value under HKEY_CURRENT_USER by name.
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name));
        }
    }

    pub fn create_shortcut(link: &Path, target: &Path, args: &str, description: &str) -> Result<(), String> {
        com();
        // SAFETY: standard IShellLinkW/IPersistFile use; all strings outlive the calls.
        unsafe {
            let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
            sl.SetPath(&HSTRING::from(target.as_os_str())).map_err(|e| e.to_string())?;
            if !args.is_empty() {
                sl.SetArguments(&HSTRING::from(args)).map_err(|e| e.to_string())?;
            }
            if let Some(dir) = target.parent() {
                sl.SetWorkingDirectory(&HSTRING::from(dir.as_os_str())).map_err(|e| e.to_string())?;
            }
            sl.SetDescription(&HSTRING::from(description)).map_err(|e| e.to_string())?;
            sl.SetIconLocation(&HSTRING::from(target.as_os_str()), 0).map_err(|e| e.to_string())?;
            let pf: IPersistFile = sl.cast().map_err(|e| e.to_string())?;
            pf.Save(&HSTRING::from(link.as_os_str()), true).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn pick_folder(start: &Path) -> Option<PathBuf> {
        com();
        // SAFETY: standard IFileOpenDialog use in folder mode; the result string is freed.
        unsafe {
            let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let opts = dlg.GetOptions().ok()?;
            dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
            let mut existing = start.to_path_buf();
            while !existing.exists() {
                existing = existing.parent()?.to_path_buf();
            }
            if let Ok(item) = windows::Win32::UI::Shell::SHCreateItemFromParsingName::<_, _, windows::Win32::UI::Shell::IShellItem>(
                &HSTRING::from(existing.as_os_str()),
                None,
            ) {
                let _ = dlg.SetFolder(&item);
            }
            dlg.Show(None).ok()?;
            let item = dlg.GetResult().ok()?;
            let name: PWSTR = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let s = name.to_string().ok();
            CoTaskMemFree(Some(name.0 as *const _));
            s.map(PathBuf::from)
        }
    }

    pub fn system_lang_is_spanish() -> bool {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // SAFETY: no arguments; returns a LANGID.
        let id = unsafe { GetUserDefaultUILanguage() };
        id & 0x3ff == 0x0a
    }

    pub fn system_dark() -> bool {
        reg_read_dword(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme") == Some(0)
    }

}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn known_folder(_: Folder) -> Option<PathBuf> {
        None
    }
    pub fn reg_write(_: &str, _: &[(&str, RegValue)]) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn reg_read_str(_: &str, _: &str) -> Option<String> {
        None
    }
    pub fn reg_read_dword(_: &str, _: &str) -> Option<u32> {
        None
    }
    pub fn reg_delete_tree(_: &str) {}
    pub fn reg_delete_value(_: &str, _: &str) {}
    pub fn create_shortcut(_: &Path, _: &Path, _: &str, _: &str) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn pick_folder(_: &Path) -> Option<PathBuf> {
        None
    }
    pub fn system_lang_is_spanish() -> bool {
        std::env::var("LANG").map(|l| l.starts_with("es")).unwrap_or(false)
    }
    pub fn system_dark() -> bool {
        false
    }
}

pub use imp::*;

#[derive(Clone, Copy)]
pub enum Folder {
    Desktop,
    Programs,
    LocalAppData,
    RoamingAppData,
}

pub enum RegValue {
    Str(String),
    Dword(u32),
}

/// Starts a program without waiting for it and without a console window.
pub fn spawn_detached(exe: &Path, args: &[&str]) -> std::io::Result<()> {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn().map(|_| ())
}

/// Runs a program and waits; returns its standard output on success.
pub fn run_and_wait(exe: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Asks a running Downloader Pro to quit (it may be waiting in the background)
/// and waits for it to go. Returns true if it was running and has quit;
/// false if it wasn't running. Err if it is still running after the wait.
pub fn quit_app() -> Result<bool, ()> {
    use std::io::{Read, Write};
    if !app_running() {
        return Ok(false);
    }
    if let Ok(mut s) = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], 47321).into(), std::time::Duration::from_millis(400)) {
        let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(1500)));
        // The app only accepts this with its own header and without a web page's origin.
        let _ = s.write_all(b"GET /quit HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Descargador: 1\r\nConnection: close\r\n\r\n");
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
    }
    // It pauses its downloads and saves its list first; that's quick.
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if !app_running() {
            // A moment for the process to end and let go of its file.
            std::thread::sleep(std::time::Duration::from_millis(700));
            return Ok(true);
        }
    }
    Err(())
}

/// Is a copy of Downloader Pro running right now? (It answers on its local port
/// with the app id "Descargador", kept for the browser extension.)
pub fn app_running() -> bool {
    use std::io::{Read, Write};
    let Ok(mut s) = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], 47321).into(), std::time::Duration::from_millis(400)) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(800)));
    if s.write_all(b"GET /ping HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").is_err() {
        return false;
    }
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out.contains("Descargador")
}
