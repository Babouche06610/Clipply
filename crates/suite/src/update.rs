//! Once a day an app asks the studio panel "is there something newer than me?". It sends its name
//! and its version, nothing else. The new program is only used if its size and SHA-256 are the
//! ones the panel announced, and only after the user pressed Update.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Where the apps look. Can be changed when building: BOX2_PANEL=https://… cargo build
pub const PANEL: &str = match option_env!("BOX2_PANEL") {
    Some(p) => p,
    None => "https://box2-panel.runemodpro.workers.dev",
};
const LIMIT: u64 = 600 << 20;

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Reply {
    pub version: String,
    pub notes: String,
    pub size: u64,
    pub sha256: String,
    pub message: Option<Message>,
}
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub id: i64,
    pub text: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Idle,
    Looking,
    /// Asked by hand: nothing newer.
    Latest,
    Ready(Reply),
    Getting(Reply),
    /// In place: the app can start again.
    Done(PathBuf),
    Failed(String),
}
static STATE: Mutex<State> = Mutex::new(State::Idle);
static NEWS: Mutex<Option<Message>> = Mutex::new(None);
pub fn state() -> State {
    STATE.lock().unwrap().clone()
}
fn put(s: State) {
    *STATE.lock().unwrap() = s;
}
/// "Later"
pub fn dismiss() {
    put(State::Idle);
}
pub fn news() -> Option<Message> {
    NEWS.lock().unwrap().clone()
}
pub fn news_read() {
    if let (Some(m), Some(me)) = (NEWS.lock().unwrap().take(), crate::me()) {
        sys::save_json(me.app, "news.json", &m.id);
    }
}

/// 3.10.0 is newer than 3.9.9.
pub fn newer(a: &str, b: &str) -> bool {
    let k = |v: &str| -> Vec<u64> { v.split('.').map(|n| n.parse().unwrap_or(0)).chain([0, 0, 0]).take(3).collect() };
    k(a) > k(b)
}
fn valid(r: &Reply) -> bool {
    r.size > 0 && r.size <= LIMIT && r.sha256.len() == 64 && r.sha256.bytes().all(|c| c.is_ascii_hexdigit()) && r.version.len() < 20 && r.version.bytes().all(|c| c.is_ascii_digit() || c == b'.')
}

/// Always the panel's own address, whatever the reply says.
fn address(app: &str, version: &str) -> String {
    format!("{PANEL}/dl/{app}/{version}")
}
/// At most once every 20 hours, unless asked by hand.
pub fn check(now: bool) {
    let Some(me) = crate::me() else { return };
    if !now && !crate::prefs().updates {
        return;
    }
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let last: u64 = sys::load_json(me.app, "checked.json");
    if !now && t >= last && t - last < 20 * 3600 {
        return;
    }
    if now {
        put(State::Looking);
    }
    std::thread::spawn(move || {
        if !now {
            std::thread::sleep(std::time::Duration::from_millis(2500));
        }
        let f = sys::data_dir(me.app).join("check.json");
        std::fs::remove_file(&f).ok();
        let r = fetch(&format!("{PANEL}/v1/check?app={}&v={}&t={t}", me.app, me.version), &f).ok().and_then(|_| serde_json::from_slice::<Reply>(&std::fs::read(&f).ok()?).ok());
        std::fs::remove_file(&f).ok();
        let Some(mut r) = r else {
            if now {
                put(State::Failed("The update server did not answer. Try again later.".into()));
            }
            return;
        };
        sys::save_json(me.app, "checked.json", &t);
        if let Some(m) = r.message.take().filter(|m| m.id != sys::load_json::<i64>(me.app, "news.json") && !m.text.trim().is_empty()) {
            *NEWS.lock().unwrap() = Some(m);
        }
        if valid(&r) && newer(&r.version, me.version) {
            put(State::Ready(r));
        } else if now {
            put(State::Latest);
        }
    });
}

/// Downloads, verifies, and swaps the program.
pub fn install() {
    let State::Ready(r) = state() else { return };
    let Some(me) = crate::me() else { return };
    put(State::Getting(r.clone()));
    std::thread::spawn(move || {
        put(match std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| swap(&r, &exe, |f| fetch(&address(me.app, &r.version), f))) {
            Ok(exe) => State::Done(exe),
            Err(e) => State::Failed(format!("{} was not updated. {e}", title(me.app))),
        });
    });
}
pub fn title(app: &str) -> String {
    if app == "gamevault" { "GameVault".into() } else { app[..1].to_uppercase() + &app[1..] }
}
fn beside(exe: &Path, ext: &str) -> PathBuf {
    let mut n = exe.file_name().unwrap_or_default().to_os_string();
    n.push(ext);
    exe.with_file_name(n)
}
/// Size so far, for the progress line.
pub fn progress() -> f32 {
    match (state(), std::env::current_exe()) {
        (State::Getting(r), Ok(exe)) => std::fs::metadata(beside(&exe, ".new")).map_or(0., |m| (m.len() as f64 / r.size.max(1) as f64) as f32).min(1.),
        _ => 0.,
    }
}
fn swap(r: &Reply, exe: &Path, get: impl Fn(&Path) -> Result<(), String>) -> Result<PathBuf, String> {
    let (new, old) = (beside(exe, ".new"), beside(exe, ".old"));
    let no = |_| "Windows does not let it write in its own folder. Move it to your desktop or documents, then try again.".to_string();
    std::fs::write(&new, b"").map_err(no)?;
    let good = get(&new).and_then(|_| verify(&new, r));
    if let Err(e) = good {
        std::fs::remove_file(&new).ok();
        return Err(e);
    }
    std::fs::remove_file(&old).ok();
    // a running program can be renamed on Windows, not overwritten
    std::fs::rename(exe, &old).map_err(no)?;
    if let Err(e) = std::fs::rename(&new, exe) {
        std::fs::rename(&old, exe).ok();
        return Err(e.to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(exe, std::fs::Permissions::from_mode(0o755)).ok();
    }
    Ok(exe.to_path_buf())
}
fn verify(f: &Path, r: &Reply) -> Result<(), String> {
    let bad = || "The download arrived damaged, so it was thrown away.".to_string();
    let mut h = Sha256::new();
    let mut fd = std::fs::File::open(f).map_err(|_| bad())?;
    let (mut buf, mut n, mut head) = (vec![0u8; 1 << 16], 0u64, [0u8; 2]);
    loop {
        let k = fd.read(&mut buf).map_err(|_| bad())?;
        if k == 0 {
            break;
        }
        if n == 0 && k > 1 {
            head = [buf[0], buf[1]];
        }
        n += k as u64;
        h.update(&buf[..k]);
    }
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if n != r.size || hex != r.sha256.to_lowercase() {
        return Err(bad());
    }
    if cfg!(windows) && head != *b"MZ" {
        return Err("What the server sent is not a program.".into());
    }
    Ok(())
}
/// Starts the new version. The caller closes the window right after.
pub fn restart(exe: &Path) {
    LEAVING.store(true, std::sync::atomic::Ordering::Relaxed);
    std::process::Command::new(exe).env("BOX2_UPDATED", std::process::id().to_string()).spawn().ok();
}
static LEAVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// True once a restart was asked: apps that stay in the background must really close.
pub fn leaving() -> bool {
    LEAVING.load(std::sync::atomic::Ordering::Relaxed)
}
/// First thing a freshly updated app does: wait for the old one to be gone, then tidy up.
pub fn finish() {
    if let Some(pid) = std::env::var("BOX2_UPDATED").ok().and_then(|p| p.parse::<u32>().ok()) {
        std::env::remove_var("BOX2_UPDATED");
        wait(pid);
    }
    if let Ok(exe) = std::env::current_exe() {
        for e in [".old", ".new"] {
            std::fs::remove_file(beside(&exe, e)).ok();
        }
    }
}
#[cfg(windows)]
fn wait(pid: u32) {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(a: u32, i: i32, p: u32) -> isize;
        fn WaitForSingleObject(h: isize, ms: u32) -> u32;
        fn CloseHandle(h: isize) -> i32;
    }
    unsafe {
        let h = OpenProcess(0x0010_0000, 0, pid);
        if h != 0 {
            WaitForSingleObject(h, 10_000);
            CloseHandle(h);
        }
    }
}
#[cfg(not(windows))]
fn wait(pid: u32) {
    for _ in 0..50 {
        if !Path::new(&format!("/proc/{pid}/exe")).exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
#[cfg(windows)]
fn fetch(url: &str, to: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "urlmon")]
    extern "system" {
        fn URLDownloadToFileW(c: *mut core::ffi::c_void, u: *const u16, f: *const u16, r: u32, cb: *mut core::ffi::c_void) -> i32;
    }
    let u: Vec<u16> = url.encode_utf16().chain([0]).collect();
    let f: Vec<u16> = to.as_os_str().encode_wide().chain([0]).collect();
    match unsafe { URLDownloadToFileW(core::ptr::null_mut(), u.as_ptr(), f.as_ptr(), 0, core::ptr::null_mut()) } {
        0 => Ok(()),
        _ => Err("The download stopped. Check the connection and try again.".into()),
    }
}
#[cfg(not(windows))]
fn fetch(url: &str, to: &Path) -> Result<(), String> {
    let ok = std::process::Command::new("curl").args(["-fsSL", "--max-time", "120", "-o"]).arg(to).arg(url).status().is_ok_and(|s| s.success());
    if ok { Ok(()) } else { Err("The download stopped. Check the connection and try again.".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reply(b: &[u8]) -> Reply {
        let hex = Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect();
        Reply { version: "3.1.0".into(), size: b.len() as u64, sha256: hex, ..Default::default() }
    }
    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("box2-upd-{n}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("App.exe"), b"MZ old").unwrap();
        d.join("App.exe")
    }
    #[test]
    fn versions() {
        assert!(newer("3.10.0", "3.9.9") && newer("4.0.0", "3.99.99") && !newer("3.0.0", "3.0.0") && !newer("2.9.9", "3.0.0") && !newer("", "3.0.0"));
    }
    #[test]
    fn strange_replies_are_refused() {
        let r = reply(b"MZ new");
        assert!(valid(&r) && address("diskly", &r.version).starts_with(PANEL));
        assert!(!valid(&Reply { sha256: "abc".into(), ..r.clone() }));
        assert!(!valid(&Reply { size: 0, ..r.clone() }) && !valid(&Reply { size: LIMIT + 1, ..r.clone() }));
        assert!(!valid(&Reply { version: "3.1.0/../x".into(), ..r }));
    }
    #[test]
    fn good_download_replaces() {
        let exe = dir("ok");
        swap(&reply(b"MZ new"), &exe, |f| std::fs::write(f, b"MZ new").map_err(|e| e.to_string())).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ new");
        assert_eq!(std::fs::read(beside(&exe, ".old")).unwrap(), b"MZ old");
    }
    #[test]
    fn damaged_download_changes_nothing() {
        for (n, body) in [("short", &b"MZ ne"[..]), ("other", b"MZ bad"), ("empty", b"")] {
            let exe = dir(n);
            assert!(swap(&reply(b"MZ new"), &exe, |f| std::fs::write(f, body).map_err(|e| e.to_string())).is_err());
            assert_eq!(std::fs::read(&exe).unwrap(), b"MZ old");
            assert!(!beside(&exe, ".new").exists());
        }
        let exe = dir("cut");
        assert!(swap(&reply(b"MZ new"), &exe, |_| Err("cut".into())).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ old");
    }
}
