//! Living in the background on Windows: the icon in the notification area
//! (with its menu and notices), taking the window off the taskbar while it
//! waits, starting with Windows, the folder picker, and handing over to a
//! copy of the app that is already running.

use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

/// What the person chose on the notification-area icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    Quit,
}

/// The value in HKCU\…\Run that starts the app with Windows.
pub const RUN_VALUE: &str = "Downloader Pro";

fn run_key() -> String {
    // Tests use their own key so the real one is never touched.
    std::env::var("DESCARGADOR_RUN_KEY")
        .ok()
        .filter(|k| !k.is_empty())
        .unwrap_or_else(|| r"Software\Microsoft\Windows\CurrentVersion\Run".into())
}

/// The command stored for starting with Windows.
pub fn autostart_command(exe: &Path) -> String {
    format!("\"{}\" --background", exe.display())
}

/// Is a copy of the app already running? It answers on the local port. If so
/// and `show` is set, it is asked to show its window. (Used at start so a
/// second launch brings the running app forward instead of starting twice.)
pub fn hand_over_to_running(show: bool) -> bool {
    use std::io::{Read, Write};
    let ask = |path: &str| -> Option<String> {
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], crate::server::port()));
        let mut s = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(400)).ok()?;
        let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(1500)));
        let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Descargador: 1\r\nConnection: close\r\n\r\n");
        s.write_all(req.as_bytes()).ok()?;
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        Some(out)
    };
    let Some(pong) = ask("/ping") else { return false };
    if !pong.contains(r#""app":"Descargador""#) {
        return false;
    }
    if show {
        let _ = ask("/show");
    }
    true
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Mutex, OnceLock};
    use windows::core::{w, HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ};
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, IShellItem, ITaskbarList, SHCreateItemFromParsingName, Shell_NotifyIconW, TaskbarList, FOS_FORCEFILESYSTEM,
        FOS_PICKFOLDERS, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, SIGDN_FILESYSPATH,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
        GetWindowLongPtrW, LoadImageW, PostMessageW, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, SetWindowLongPtrW,
        SystemParametersInfoW, TrackPopupMenu, TranslateMessage, GWL_EXSTYLE, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, MF_SEPARATOR, MF_STRING, MSG,
        SM_CXSMICON, SM_CYSMICON, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
        WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_EX_APPWINDOW,
        WS_EX_TOOLWINDOW, WS_OVERLAPPED,
    };

    const CALLBACK: u32 = WM_APP + 1;
    const MENU_OPEN: usize = 1;
    const MENU_QUIT: usize = 2;

    struct Tray {
        hwnd: isize,
        icon: isize,
        tip: String,
        tx: Mutex<Sender<TrayEvent>>,
        ctx: egui::Context,
        taskbar_created: u32,
    }
    static TRAY: OnceLock<Tray> = OnceLock::new();

    fn wide<const N: usize>(s: &str) -> [u16; N] {
        let mut out = [0u16; N];
        for (i, c) in s.encode_utf16().take(N - 1).enumerate() {
            out[i] = c;
        }
        out
    }

    fn base_data(t: &Tray) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: HWND(t.hwnd as *mut _),
            uID: 1,
            ..Default::default()
        }
    }

    fn add_icon(t: &Tray) {
        let mut nid = base_data(t);
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = CALLBACK;
        nid.hIcon = HICON(t.icon as *mut _);
        nid.szTip = wide(&t.tip);
        // SAFETY: a fully initialised NOTIFYICONDATAW for our own window.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }
    }

    fn send(ev: TrayEvent) {
        if let Some(t) = TRAY.get() {
            let _ = t.tx.lock().unwrap().send(ev);
            t.ctx.request_repaint();
        }
    }

    fn menu(hwnd: HWND) {
        // SAFETY: a popup menu owned and destroyed here; strings outlive the calls.
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return };
            let open = HSTRING::from(crate::i18n::t("tray.open"));
            let quit = HSTRING::from(crate::i18n::t("tray.quit"));
            let _ = AppendMenuW(m, MF_STRING, MENU_OPEN, &open);
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(m, MF_STRING, MENU_QUIT, &quit);
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            // Needed so the menu closes when clicking elsewhere.
            let _ = SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
            let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(m);
            match cmd.0 as usize {
                MENU_OPEN => send(TrayEvent::Open),
                MENU_QUIT => send(TrayEvent::Quit),
                _ => {}
            }
        }
    }

    extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == CALLBACK {
            match lp.0 as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => send(TrayEvent::Open),
                WM_RBUTTONUP | WM_CONTEXTMENU => menu(hwnd),
                _ => {}
            }
            return LRESULT(0);
        }
        if let Some(t) = TRAY.get() {
            // Explorer restarted: put the icon back.
            if msg == t.taskbar_created && t.taskbar_created != 0 {
                add_icon(t);
            }
        }
        // SAFETY: default handling for every other message.
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    /// Puts the icon in the notification area. Its own thread runs the
    /// window messages, so it answers even while the app's window waits
    /// minimized in the background.
    pub fn start_tray(ctx: egui::Context) -> Option<Receiver<TrayEvent>> {
        let (tx, rx) = channel();
        let (ready_tx, ready_rx) = channel::<bool>();
        std::thread::Builder::new()
            .name("tray".into())
            .spawn(move || {
                // SAFETY: a hidden window of our own class for the icon's messages;
                // all handles live as long as this thread's message loop.
                unsafe {
                    let Ok(module) = GetModuleHandleW(None) else {
                        let _ = ready_tx.send(false);
                        return;
                    };
                    let hinst = windows::Win32::Foundation::HINSTANCE(module.0);
                    let class = w!("DownloaderProTray");
                    let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: class, ..Default::default() };
                    RegisterClassW(&wc);
                    let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Downloader Pro"), WS_OVERLAPPED, 0, 0, 0, 0, None, None, hinst, None) else {
                        let _ = ready_tx.send(false);
                        return;
                    };
                    // The program's own icon (resource 1), at the small-icon size.
                    let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
                    let icon = LoadImageW(hinst, PCWSTR(1 as *const u16), IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR).map(|h| h.0 as isize).unwrap_or(0);
                    let tray = Tray {
                        hwnd: hwnd.0 as isize,
                        icon,
                        tip: "Downloader Pro".into(),
                        tx: Mutex::new(tx),
                        ctx,
                        taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                    };
                    let _ = TRAY.set(tray);
                    add_icon(TRAY.get().unwrap());
                    let _ = ready_tx.send(true);
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            })
            .ok()?;
        ready_rx.recv_timeout(std::time::Duration::from_secs(5)).ok().filter(|ok| *ok).map(|_| rx)
    }

    /// A notice from the icon (the system's own notification).
    pub fn notify(title: &str, text: &str) {
        let Some(t) = TRAY.get() else { return };
        let mut nid = base_data(t);
        nid.uFlags = NIF_INFO;
        nid.szInfoTitle = wide(title);
        nid.szInfo = wide(text);
        nid.dwInfoFlags = NIIF_USER;
        nid.hBalloonIcon = HICON(t.icon as *mut _);
        // SAFETY: modifies our own icon.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn remove_tray() {
        if let Some(t) = TRAY.get() {
            let nid = base_data(t);
            // SAFETY: removes our own icon.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
    }

    /// The native handle of the app's window.
    pub fn window_handle(frame: &eframe::Frame) -> Option<isize> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match frame.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        }
    }

    /// Takes the window off the taskbar and Alt+Tab while it waits in the
    /// background (`hide`), or puts it back.
    pub fn set_in_background(hwnd: isize, hide: bool) {
        let h = HWND(hwnd as *mut _);
        // SAFETY: changes the extended style of our own window; the taskbar
        // object is created, used and released here.
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let tool = WS_EX_TOOLWINDOW.0 as isize;
            let app = WS_EX_APPWINDOW.0 as isize;
            let new = if hide { (ex | tool) & !app } else { ex & !tool };
            SetWindowLongPtrW(h, GWL_EXSTYLE, new);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if let Ok(tb) = CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER) {
                if tb.HrInit().is_ok() {
                    let _ = if hide { tb.DeleteTab(h) } else { tb.AddTab(h) };
                }
            }
        }
    }

    /// The desktop's work area (without the taskbar), in physical pixels.
    pub fn work_area() -> Option<(f32, f32, f32, f32)> {
        let mut r = RECT::default();
        // SAFETY: SPI_GETWORKAREA fills a RECT.
        unsafe {
            SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
        }
        Some((r.left as f32, r.top as f32, r.right as f32, r.bottom as f32))
    }

    fn reg_read_str(path: &str, name: &str) -> Option<String> {
        let mut buf = vec![0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        // SAFETY: the buffer and its byte length are passed together.
        let rc = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len))
        };
        if rc != ERROR_SUCCESS {
            return None;
        }
        let chars = (len as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..chars.min(buf.len())]))
    }

    /// Where the installer put the program (its own registry key).
    pub fn installed_dir() -> Option<PathBuf> {
        let key = match std::env::var("DESCARGADOR_SETUP_REG_ROOT") {
            Ok(root) if !root.is_empty() => format!(r"{root}\App"),
            _ => r"Software\DownloaderPro".to_string(),
        };
        reg_read_str(&key, "InstallDir").map(PathBuf::from)
    }

    pub fn autostart_enabled() -> bool {
        let mut len = 0u32;
        // SAFETY: asks only for the size of the value.
        let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(run_key()), &HSTRING::from(RUN_VALUE), RRF_RT_REG_SZ, None, None, Some(&mut len)) };
        rc == ERROR_SUCCESS
    }

    pub fn set_autostart(on: bool) -> Result<(), String> {
        let key = HSTRING::from(run_key());
        let name = HSTRING::from(RUN_VALUE);
        let rc = if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let data: Vec<u16> = autostart_command(&exe).encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: a NUL-terminated UTF-16 string and its byte length.
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, REG_SZ.0, Some(data.as_ptr() as *const _), (data.len() * 2) as u32) }
        } else {
            // SAFETY: deletes one value of our own.
            let rc = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name) };
            if rc == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                ERROR_SUCCESS
            } else {
                rc
            }
        };
        if rc == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("{rc:?}"))
        }
    }

    /// The system's folder picker (blocks; call it from a helper thread).
    pub fn pick_folder(start: &Path) -> Option<PathBuf> {
        // SAFETY: standard IFileOpenDialog use in folder mode; the result string is freed.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let opts = dlg.GetOptions().ok()?;
            dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
            let mut existing = start.to_path_buf();
            while !existing.exists() {
                existing = existing.parent()?.to_path_buf();
            }
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(existing.as_os_str()), None) {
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
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn start_tray(_: egui::Context) -> Option<Receiver<TrayEvent>> {
        None
    }
    pub fn notify(_: &str, _: &str) {}
    pub fn remove_tray() {}
    pub fn window_handle(_: &eframe::Frame) -> Option<isize> {
        None
    }
    pub fn set_in_background(_: isize, _: bool) {}
    pub fn work_area() -> Option<(f32, f32, f32, f32)> {
        None
    }
    pub fn autostart_enabled() -> bool {
        false
    }
    pub fn installed_dir() -> Option<PathBuf> {
        None
    }
    pub fn set_autostart(_: bool) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn pick_folder(_: &Path) -> Option<PathBuf> {
        None
    }
}

pub use imp::*;
