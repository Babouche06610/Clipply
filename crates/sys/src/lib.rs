//! Shared helpers for every BOX² Studio app: sizes, settings, Windows shell actions.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const STUDIO: &str = "BOX² Studio";
pub const SUPPORT_URL: &str = "https://buymeacoffee.com/box2studio";

/// Human readable size, French units (o, Ko, Mo, Go, To), 1024 based like Windows Explorer.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{} {}", bytes, UNITS[0])
    } else if v >= 100.0 {
        format!("{:.0} {}", v, UNITS[i])
    } else {
        format!("{:.1} {}", v, UNITS[i])
    }
}

/// Thousands separated count, French style ("12 345").
pub fn format_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Settings {
    /// 0 = follow Windows, 1 = dark, 2 = light
    pub theme: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { theme: 0 }
    }
}

fn settings_path(app: &str) -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(base).join("BOX2").join(app).join("settings.json"))
}

pub fn load_settings(app: &str) -> Settings {
    settings_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(app: &str, s: &Settings) {
    if let Some(p) = settings_path(app) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, serde_json::to_string_pretty(s).unwrap_or_default());
    }
}

/// True when Windows is set to dark apps (registry AppsUseLightTheme = 0). Elsewhere: dark.
pub fn system_prefers_dark() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(out) = Command::new("reg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "/v", "AppsUseLightTheme"])
            .output()
        {
            let s = String::from_utf8_lossy(&out.stdout);
            return !s.contains("0x1");
        }
    }
    true
}

/// Opens a web page in the default browser.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        shell_open(std::ffi::OsStr::new(url));
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

/// Shows a file or folder selected in Windows Explorer.
pub fn reveal(path: &Path) {
    #[cfg(windows)]
    {
        let arg = format!("/select,\"{}\"", path.display());
        let _ = std::process::Command::new("explorer").raw_arg_compat(&arg).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn();
    }
}

/// Opens a folder in Windows Explorer.
pub fn open_folder(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

#[cfg(windows)]
trait RawArgCompat {
    fn raw_arg_compat(&mut self, s: &str) -> &mut Self;
}
#[cfg(windows)]
impl RawArgCompat for std::process::Command {
    fn raw_arg_compat(&mut self, s: &str) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.raw_arg(s)
    }
}

/// True for paths Diskly must never offer to delete: drive roots and the Windows folder.
pub fn is_protected(path: &Path) -> bool {
    if path.parent().is_none() {
        return true;
    }
    #[cfg(windows)]
    {
        let p = path.display().to_string().to_lowercase();
        let win = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
        if p == win || p.starts_with(&format!("{win}\\")) {
            return true;
        }
    }
    false
}

/// Sends a file or folder to the Recycle Bin (never a permanent delete).
pub fn send_to_recycle_bin(path: &Path) -> Result<(), String> {
    if is_protected(path) {
        return Err("This location is protected and will not be deleted.".into());
    }
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
        let mut wide: Vec<u16> = path.as_os_str().encode_wide_compat();
        wide.push(0);
        wide.push(0); // double-null terminated list
        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: PCWSTR(wide.as_ptr()),
            fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0) as u16,
            ..Default::default()
        };
        let r = unsafe { SHFileOperationW(&mut op) };
        if r == 0 && !op.fAnyOperationsAborted.as_bool() {
            Ok(())
        } else {
            Err(format!("Windows could not move this item (code {r})."))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("The Recycle Bin is only available on Windows.".into())
    }
}

#[cfg(windows)]
trait EncodeWide {
    fn encode_wide_compat(&self) -> Vec<u16>;
}
#[cfg(windows)]
impl EncodeWide for std::ffi::OsStr {
    fn encode_wide_compat(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().collect()
    }
}

#[derive(Clone, Debug)]
pub struct Drive {
    pub root: PathBuf,
    pub label: String,
    pub total: u64,
    pub free: u64,
}

/// Lists the fixed and removable drives with their space (Windows), or `/` elsewhere.
pub fn drives() -> Vec<Drive> {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDrives, GetVolumeInformationW};
        let mask = unsafe { GetLogicalDrives() };
        let mut out = vec![];
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root = format!("{letter}:\\");
            let w: Vec<u16> = root.encode_utf16().chain([0]).collect();
            let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
            let ok = unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut avail), Some(&mut total), Some(&mut free)) };
            if ok.is_err() || total == 0 {
                continue;
            }
            let mut name = [0u16; 128];
            let _ = unsafe { GetVolumeInformationW(PCWSTR(w.as_ptr()), Some(&mut name), None, None, None, None) };
            let len = name.iter().position(|&c| c == 0).unwrap_or(0);
            let vol = String::from_utf16_lossy(&name[..len]);
            let label = if vol.is_empty() { format!("Local Disk ({letter}:)") } else { format!("{vol} ({letter}:)") };
            out.push(Drive { root: PathBuf::from(root), label, total, free });
        }
        out
    }
    #[cfg(not(windows))]
    {
        vec![Drive { root: PathBuf::from("/"), label: "System (/)".into(), total: 0, free: 0 }]
    }
}


/// True when the UI should be dark for a theme mode (0 = follow Windows, 1 = dark, 2 = light).
pub fn resolve_dark(mode: i32) -> bool {
    match mode {
        1 => true,
        2 => false,
        _ => system_prefers_dark(),
    }
}

/// Per-app data folder: %LOCALAPPDATA%\BOX2\<app>
pub fn data_dir(app: &str) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("HOME")).unwrap_or_else(|| ".".into());
    let p = PathBuf::from(base).join("BOX2").join(app);
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn load_json<T: serde::de::DeserializeOwned + Default>(app: &str, file: &str) -> T {
    std::fs::read_to_string(data_dir(app).join(file)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Writes atomically (temp file + rename) so a crash never leaves a half-written file.
pub fn save_json<T: serde::Serialize>(app: &str, file: &str, value: &T) {
    let dir = data_dir(app);
    let tmp = dir.join(format!("{file}.tmp"));
    if std::fs::write(&tmp, serde_json::to_vec_pretty(value).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, dir.join(file));
    }
}

/// Runs a console tool without flashing a console window; returns stdout as text.
pub fn run_hidden(program: &str, args: &[&str]) -> Option<String> {
    let mut c = std::process::Command::new(program);
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}



/// "22/12/2026 18:40" in local time.
pub fn format_time(t: std::time::SystemTime) -> String {
    let dt: chrono::DateTime<chrono::Local> = t.into();
    dt.format("%d %b %Y, %H:%M").to_string()
}

/// Opens a file with its default program (or a folder in Explorer).
pub fn open_path(path: &Path) {
    #[cfg(windows)]
    {
        shell_open(path.as_os_str());
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

/// ShellExecuteW "open": no cmd.exe in between, so file names are never interpreted.
#[cfg(windows)]
pub fn shell_open(target: &std::ffi::OsStr) {
    shell_run(target, "");
}
/// Same, with arguments for a program. False when Windows could not open it.
#[cfg(windows)]
pub fn shell_run(target: &std::ffi::OsStr, args: &str) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let w: Vec<u16> = target.encode_wide().chain([0]).collect();
    let verb: Vec<u16> = "open".encode_utf16().chain([0]).collect();
    let a: Vec<u16> = args.encode_utf16().chain([0]).collect();
    let params = if args.is_empty() { PCWSTR::null() } else { PCWSTR(a.as_ptr()) };
    let r = unsafe { ShellExecuteW(None, PCWSTR(verb.as_ptr()), PCWSTR(w.as_ptr()), params, PCWSTR::null(), SW_SHOWNORMAL) };
    r.0 as isize > 32
}

/// Puts text on the clipboard.
pub fn copy_text(text: &str) -> bool {
    #[cfg(windows)]
    {
        arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_owned())).is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        false
    }
}

/// Returns true when the name contains a wildcard (* or ?).
pub fn has_wildcard(p: &str) -> bool {
    p.contains('*') || p.contains('?')
}

/// Case-sensitive wildcard match (lower-case both sides first for a case-insensitive match).
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti, mut star, mut mark) = (0usize, 0usize, usize::MAX, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ti;
            pi += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}


/// The user's Pictures folder (follows OneDrive redirection on Windows).
pub fn pictures_dir() -> PathBuf {
    #[cfg(windows)]
    {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
        unsafe {
            if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None) {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const _));
                if !s.is_empty() {
                    return PathBuf::from(s);
                }
            }
        }
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).unwrap_or_else(|| ".".into());
    PathBuf::from(home).join("Pictures")
}

#[cfg(windows)]
mod wnd {
    use std::ffi::c_void;
    #[link(name = "user32")]
    extern "system" {
        pub fn FindWindowW(c: *const u16, t: *const u16) -> *mut c_void;
        pub fn ShowWindow(h: *mut c_void, n: i32) -> i32;
        pub fn SetForegroundWindow(h: *mut c_void) -> i32;
        pub fn IsWindowVisible(h: *mut c_void) -> i32;
        pub fn IsIconic(h: *mut c_void) -> i32;
    }
    pub fn find(title: &str) -> *mut c_void {
        let t: Vec<u16> = title.encode_utf16().chain([0]).collect();
        let c: Vec<u16> = "Window Class".encode_utf16().chain([0]).collect(); // the class our window library uses
        unsafe { FindWindowW(c.as_ptr(), t.as_ptr()) }
    }
}
/// Shows or hides one of our windows from any thread (used by apps that stay in the background).
pub fn show_window(title: &str, on: bool) {
    #[cfg(windows)]
    unsafe {
        let h = wnd::find(title);
        if h.is_null() {
            return;
        }
        if on {
            wnd::ShowWindow(h, if wnd::IsIconic(h) != 0 { 9 } else { 5 });
            wnd::SetForegroundWindow(h);
        } else {
            wnd::ShowWindow(h, 0);
        }
    }
    let _ = (title, on);
}
pub fn window_visible(title: &str) -> bool {
    #[cfg(windows)]
    unsafe {
        let h = wnd::find(title);
        return !h.is_null() && wnd::IsWindowVisible(h) != 0 && wnd::IsIconic(h) == 0;
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        true
    }
}
/// True if this is the first copy; otherwise brings the running one to the front.
pub fn first_copy(title: &str) -> bool {
    #[cfg(windows)]
    if !wnd::find(title).is_null() {
        show_window(title, true);
        return false;
    }
    let _ = title;
    true
}
/// Starts the app with Windows for this user (`--background`), or stops doing so.
#[cfg(windows)]
pub fn set_autostart(name: &str, on: bool) {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    if on {
        run_hidden("reg", &["add", key, "/v", name, "/t", "REG_SZ", "/d", &format!("\"{exe}\" --background"), "/f"]);
    } else {
        run_hidden("reg", &["delete", key, "/v", name, "/f"]);
    }
}
#[cfg(windows)]
pub fn autostart(name: &str) -> bool {
    run_hidden("reg", &["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", name]).is_some_and(|o| o.contains(name))
}
#[cfg(not(windows))]
pub fn set_autostart(_name: &str, _on: bool) {}
#[cfg(not(windows))]
pub fn autostart(_name: &str) -> bool {
    false
}
