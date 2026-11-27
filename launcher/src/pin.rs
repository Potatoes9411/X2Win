//! Shortcuts and pins for either program ("Play GTA VI.exe" or "X2Win Launcher.exe").
//!
//! - Desktop and Start menu (All apps): a shortcut, made directly.
//! - Taskbar: Windows 11's own "Pin to taskbar?" prompt (TaskbarManager), which
//!   unpackaged programs may use since the 2025-2026 updates. The request
//!   must come from the pinned program itself, with a window in front and a
//!   Start menu shortcut carrying the same app id, so the launcher starts
//!   `<program> --pin-taskbar` and reads its exit code.
//! - Start menu Pinned grid: Windows has no way for a program to ask; the
//!   launcher opens the Apps folder for a right-click "Pin to Start".

use crate::settings::{art, root};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemAlloc, CoTaskMemFree,
    IPersistFile,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath,
    SetCurrentProcessExplicitAppUserModelID, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ASFW_ANY, CreateWindowExW, DestroyWindow, DispatchMessageW, GetSystemMetrics, MSG,
    PM_REMOVE, PeekMessageW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, SendMessageW, SetForegroundWindow, ShowWindow,
    TranslateMessage, WINDOW_EX_STYLE, WM_SETFONT, WS_BORDER, WS_POPUP, WS_VISIBLE,
};
use windows::UI::Shell::TaskbarManager;
use windows::core::{HSTRING, Interface, PWSTR, w};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Which {
    Game,
    Launcher,
}

impl Which {
    /// The running program: "Play ..." is the game, anything else the launcher.
    pub fn current() -> Which {
        let name = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
            .unwrap_or_default();
        if name.starts_with("play") { Which::Game } else { Which::Launcher }
    }
    pub fn exe(self) -> PathBuf {
        root().join(match self {
            Which::Game => "Play GTA VI.exe",
            Which::Launcher => "X2Win Launcher.exe",
        })
    }
    /// The shortcut's name (what Start, the taskbar and the prompt show).
    pub fn name(self) -> &'static str {
        match self {
            Which::Game => "Grand Theft Auto VI",
            Which::Launcher => "X2Win Launcher",
        }
    }
    /// Windows' app id: ties the window, the shortcut and the pin together.
    pub fn app_id(self) -> &'static str {
        match self {
            Which::Game => "X2Win.PlayGTAVI",
            Which::Launcher => "X2Win.Launcher",
        }
    }
}

/// Gives this process its app id; call before any window is made.
pub fn set_process_app_id() {
    let id = HSTRING::from(Which::current().app_id());
    // SAFETY: a valid wide string for the call's duration.
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&id) };
}

fn com() {
    // SAFETY: plain COM start for this thread; a second call just returns S_FALSE.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

fn known_folder(id: &windows::core::GUID) -> Result<PathBuf, String> {
    // SAFETY: the returned buffer is freed with CoTaskMemFree as documented.
    unsafe {
        let p: PWSTR = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).map_err(|e| e.message())?;
        let path = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(PathBuf::from(path))
    }
}

pub fn desktop_dir() -> Result<PathBuf, String> {
    known_folder(&FOLDERID_Desktop)
}

pub fn start_dir() -> Result<PathBuf, String> {
    known_folder(&FOLDERID_Programs)
}

pub fn shortcut_path(which: Which, dir: &Path) -> PathBuf {
    dir.join(format!("{}.lnk", which.name()))
}

/// Makes (or replaces) `<dir>\<name>.lnk` for the program, with the game's
/// icon and the program's app id.
pub fn shortcut(which: Which, dir: &Path) -> Result<PathBuf, String> {
    let exe = which.exe();
    if !exe.is_file() {
        return Err(format!("{} is missing: run Setup to build it.", exe.display()));
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let lnk = shortcut_path(which, dir);
    let icon = art("icon.ico");
    let icon = if icon.is_file() { icon } else { exe.clone() };
    make_link(&exe, &lnk, which.app_id(), &icon)?;
    Ok(lnk)
}

fn make_link(exe: &Path, lnk: &Path, app_id: &str, icon: &Path) -> Result<PathBuf, String> {
    let name = lnk.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    if let Some(dir) = lnk.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    com();
    // SAFETY: COM calls on interfaces we own; every string outlives its call.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message())?;
        link.SetPath(&HSTRING::from(exe.as_os_str())).map_err(|e| e.message())?;
        link.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap_or(exe).as_os_str())).map_err(|e| e.message())?;
        link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0).map_err(|e| e.message())?;
        link.SetDescription(&HSTRING::from(name.as_str())).map_err(|e| e.message())?;
        // The app id as a VT_LPWSTR value. The string must come from the COM
        // allocator: the shell may free it with CoTaskMemFree.
        let wide: Vec<u16> = app_id.encode_utf16().chain(Some(0)).collect();
        let id = CoTaskMemAlloc(wide.len() * 2) as *mut u16;
        if id.is_null() {
            return Err("out of memory".to_owned());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), id, wide.len());
        let value = PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_LPWSTR,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 { pwszVal: PWSTR(id) },
                }),
            },
        };
        let store: IPropertyStore = link.cast().map_err(|e| e.message())?;
        store.SetValue(&PKEY_AppUserModel_ID, &value).map_err(|e| e.message())?;
        store.Commit().map_err(|e| e.message())?;
        let file: IPersistFile = link.cast().map_err(|e| e.message())?;
        file.Save(&HSTRING::from(lnk.as_os_str()), true).map_err(|e| e.message())?;
    }
    Ok(lnk.to_path_buf())
}

/// Start menu shortcuts for both programs (the taskbar prompt needs them).
pub fn start_shortcuts() {
    if let Ok(dir) = start_dir() {
        for which in [Which::Game, Which::Launcher] {
            if which.exe().is_file() {
                let _ = shortcut(which, &dir);
            }
        }
    }
}

pub fn open_apps_folder() {
    let _ = Command::new("explorer.exe").arg("shell:AppsFolder").spawn();
}

#[derive(Debug, PartialEq)]
pub enum TaskbarResult {
    Pinned,
    AlreadyPinned,
    Declined,
    NotAllowed,
    Failed(String),
}

/// From the launcher: asks `<program> --pin-taskbar` to show the prompt.
pub fn request_taskbar(which: Which) -> TaskbarResult {
    let exe = which.exe();
    if !exe.is_file() {
        return TaskbarResult::Failed(format!("{} is missing: run Setup to build it.", exe.display()));
    }
    let dir = match start_dir() {
        Ok(d) => d,
        Err(e) => return TaskbarResult::Failed(e),
    };
    let fresh = !shortcut_path(which, &dir).is_file();
    if let Err(e) = shortcut(which, &dir) {
        return TaskbarResult::Failed(e);
    }
    if fresh {
        // Give Explorer a moment to see a brand-new Start menu shortcut.
        std::thread::sleep(Duration::from_secs(2));
    }
    // SAFETY: lets the child bring its window to the front.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    match Command::new(&exe).arg("--pin-taskbar").current_dir(root()).status() {
        Ok(s) => match s.code() {
            Some(0) => TaskbarResult::Pinned,
            Some(4) => TaskbarResult::AlreadyPinned,
            Some(1) => TaskbarResult::Declined,
            Some(2) => TaskbarResult::NotAllowed,
            other => TaskbarResult::Failed(format!("the pin request ended with code {other:?}")),
        },
        Err(e) => TaskbarResult::Failed(e.to_string()),
    }
}

/// `--pin-taskbar`: shows a small window in front and asks Windows to pin this
/// program. Exit codes: 0 pinned, 4 already pinned, 1 declined, 2 not
/// allowed here, 3 error.
pub fn taskbar_child() -> i32 {
    com();
    // SAFETY: a plain STATIC window owned by this thread, destroyed below.
    let hwnd = unsafe {
        let (w, h) = (340, 70);
        let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - h) / 2;
        let instance = GetModuleHandleW(None).ok();
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("  Pinning to the taskbar..."),
            WS_POPUP | WS_VISIBLE | WS_BORDER,
            x,
            y,
            w,
            h,
            None,
            None,
            instance.map(Into::into),
            None,
        )
        .ok()
    };
    if let Some(hwnd) = hwnd {
        // SAFETY: our own window.
        unsafe {
            let _ = SendMessageW(hwnd, WM_SETFONT, Some(WPARAM(0)), Some(LPARAM(1)));
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
    pump(Duration::from_millis(250));
    let code = match ask_taskbar() {
        Ok(code) => code,
        Err(e) => {
            log(&format!("taskbar pin failed: {e}"));
            3
        }
    };
    if let Some(hwnd) = hwnd {
        // SAFETY: our own window.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
    code
}

fn ask_taskbar() -> windows::core::Result<i32> {
    let tm = TaskbarManager::GetDefault()?;
    if !tm.IsSupported()? || !tm.IsPinningAllowed()? {
        log("taskbar pin: Windows does not allow the request here (IsPinningAllowed = false)");
        return Ok(2);
    }
    let pinned = wait(tm.IsCurrentAppPinnedAsync()?)?;
    if pinned {
        return Ok(4);
    }
    Ok(if wait(tm.RequestPinCurrentAppAsync()?)? { 0 } else { 1 })
}

/// Waits for a Windows async call while keeping this thread's window alive.
fn wait(op: windows_future::IAsyncOperation<bool>) -> windows::core::Result<bool> {
    use windows_future::AsyncStatus;
    loop {
        if op.Status()? != AsyncStatus::Started {
            return op.GetResults();
        }
        pump(Duration::from_millis(30));
    }
}

fn pump(time: Duration) {
    let end = std::time::Instant::now() + time;
    loop {
        let mut msg = MSG::default();
        // SAFETY: standard message loop on this thread.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if std::time::Instant::now() >= end {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn log(line: &str) {
    let dir = crate::game::logs();
    let _ = std::fs::create_dir_all(&dir);
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("pin.log")) {
        let _ = writeln!(f, "{line}");
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_with_app_id_saves_twice() {
        let dir = std::env::temp_dir().join(format!("x2win-pin-test-{}", std::process::id()));
        let exe = std::env::current_exe().unwrap();
        for _ in 0..2 {
            let lnk = make_link(&exe, &dir.join("t.lnk"), "X2Win.Test", &exe).unwrap();
            assert!(lnk.is_file());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
