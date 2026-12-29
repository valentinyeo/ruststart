use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::model::AppEntry;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageRecord {
    pub count: u32,
    pub last_used_unix: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherState {
    pub pinned: Vec<String>,
    pub usage: HashMap<String, UsageRecord>,
    pub position: String,
    pub hotkey: String,
    pub theme: String,
}

impl Default for LauncherState {
    fn default() -> Self {
        Self {
            pinned: Vec::new(),
            usage: HashMap::new(),
            position: "left".to_string(),
            hotkey: "alt+space".to_string(),
            theme: "auto".to_string(),
        }
    }
}

impl LauncherState {
    pub fn default_dir() -> PathBuf {
        if let Ok(custom) = env::var("RUSTSTART_DIR") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        if let Ok(appdata) = env::var("APPDATA") {
            if !appdata.trim().is_empty() {
                return PathBuf::from(appdata).join("ruststart");
            }
        }
        if let Ok(home) = env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home).join(".config").join("ruststart");
            }
        }
        PathBuf::from(".ruststart")
    }

    pub fn default_state_path() -> PathBuf {
        Self::default_dir().join("state.json")
    }

    pub fn default_cache_path() -> PathBuf {
        Self::default_dir().join("apps-cache.json")
    }

    pub fn load_from_path(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_atomic(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| format!("serialize: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| format!("write tmp: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("rename tmp: {e}"))?;
        Ok(())
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned.iter().any(|p| p.eq_ignore_ascii_case(id))
    }

    pub fn toggle_pin(&mut self, id: &str) -> bool {
        if let Some(pos) = self.pinned.iter().position(|p| p.eq_ignore_ascii_case(id)) {
            self.pinned.remove(pos);
            false
        } else {
            self.pinned.push(id.to_string());
            true
        }
    }

    pub fn record_launch(&mut self, id: &str, now_unix: u64) {
        let entry = self.usage.entry(id.to_string()).or_default();
        entry.count = entry.count.saturating_add(1);
        entry.last_used_unix = entry.last_used_unix.max(now_unix);
    }

    pub fn launch_count(&self, id: &str) -> u32 {
        self.usage.get(id).map(|u| u.count).unwrap_or(0)
    }

    pub fn last_used(&self, id: &str) -> u64 {
        self.usage.get(id).map(|u| u.last_used_unix).unwrap_or(0)
    }

    pub fn merge_external_count(&mut self, id: &str, count: u32) {
        if count == 0 {
            return;
        }
        let entry = self.usage.entry(id.to_string()).or_default();
        if count > entry.count {
            entry.count = count;
        }
    }

    pub fn frecency_bonus(&self, id: &str) -> i32 {
        let c = self.launch_count(id).min(200) as i32;
        c * 20
    }
}

pub fn load_app_cache(path: &Path) -> Vec<AppEntry> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_app_cache(path: &Path, entries: &[AppEntry]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create dir: {e}"))?;
    }
    let json = serde_json::to_string(entries).map_err(|e| format!("serialize cache: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("write cache: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("rename cache: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_pin_is_reversible() {
        let mut st = LauncherState::default();
        assert!(st.toggle_pin("app:1"));
        assert!(st.is_pinned("app:1"));
        assert!(!st.toggle_pin("app:1"));
        assert!(!st.is_pinned("app:1"));
    }

    #[test]
    fn record_launch_increments_and_caps_bonus() {
        let mut st = LauncherState::default();
        for i in 1..=250 {
            st.record_launch("app:a", i * 10);
        }
        assert_eq!(st.launch_count("app:a"), 250);
        assert_eq!(st.frecency_bonus("app:a"), 200 * 20);
    }
}
