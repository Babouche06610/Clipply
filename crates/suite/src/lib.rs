//! What every BOX² Studio app shares: its version, and updates from the studio panel.
pub mod update;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

/// Choices made once for the whole suite: %LOCALAPPDATA%\BOX2\suite\suite.json
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Prefs {
    pub updates: bool,
}
impl Default for Prefs {
    fn default() -> Self {
        Prefs { updates: true }
    }
}
static PREFS: Mutex<Option<Prefs>> = Mutex::new(None);
pub fn prefs() -> Prefs {
    *PREFS.lock().unwrap().get_or_insert_with(|| sys::load_json("suite", "suite.json"))
}
pub fn set_prefs(p: Prefs) {
    *PREFS.lock().unwrap() = Some(p);
    sys::save_json("suite", "suite.json", &p);
}

pub struct Me {
    /// "diskly"
    pub app: &'static str,
    pub version: &'static str,
}
static ME: OnceLock<Me> = OnceLock::new();
pub fn me() -> Option<&'static Me> {
    ME.get()
}
/// First line of every `main`. Ends an update if one was running, then looks for the next one.
pub fn start(app: &'static str, version: &'static str) {
    if ME.set(Me { app, version }).is_ok() {
        update::finish();
        update::check(false);
    }
}
