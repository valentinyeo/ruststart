use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EntrySource {
    RustTools,
    StartMenuUser,
    StartMenuCommon,
    AppsFolder,
    System,
}

impl EntrySource {
    pub fn priority(self) -> u8 {
        match self {
            Self::RustTools => 5,
            Self::StartMenuUser => 4,
            Self::StartMenuCommon => 3,
            Self::AppsFolder => 2,
            Self::System => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SystemAction {
    Settings,
    Explorer,
    TaskManager,
    Terminal,
    Lock,
    Sleep,
    Restart,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaunchTarget {
    Shortcut(String),
    AppModelId(String),
    SystemAction(SystemAction),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub launch: LaunchTarget,
    pub source: EntrySource,
}

impl AppEntry {
    pub fn normalized_name(&self) -> String {
        self.name.trim().to_ascii_lowercase()
    }
}

pub fn is_junk_shortcut(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    let bad_prefixes = [
        "uninstall",
        "remove ",
        "readme",
        "read me",
        "release notes",
        "license",
        "help ",
        "manual",
        "website",
        "visit ",
        "documentation",
        "changelog",
    ];
    if bad_prefixes.iter().any(|p| lower.starts_with(p)) {
        return true;
    }
    lower.contains("uninstall") || lower.ends_with(" help") || lower.ends_with(" website")
}

pub fn builtin_system_entries() -> Vec<AppEntry> {
    vec![
        AppEntry {
            id: "sys:settings".to_string(),
            name: "Settings".to_string(),
            subtitle: "Windows System".to_string(),
            launch: LaunchTarget::SystemAction(SystemAction::Settings),
            source: EntrySource::System,
        },
        AppEntry {
            id: "sys:explorer".to_string(),
            name: "File Explorer".to_string(),
            subtitle: "Windows System".to_string(),
            launch: LaunchTarget::SystemAction(SystemAction::Explorer),
            source: EntrySource::System,
        },
        AppEntry {
            id: "sys:taskmgr".to_string(),
            name: "Task Manager".to_string(),
            subtitle: "Windows System".to_string(),
            launch: LaunchTarget::SystemAction(SystemAction::TaskManager),
            source: EntrySource::System,
        },
        AppEntry {
            id: "sys:terminal".to_string(),
            name: "Windows Terminal".to_string(),
            subtitle: "Windows System".to_string(),
            launch: LaunchTarget::SystemAction(SystemAction::Terminal),
            source: EntrySource::System,
        },
        AppEntry {
            id: "sys:lock".to_string(),
            name: "Lock PC".to_string(),
            subtitle: "Power Action".to_string(),
            launch: LaunchTarget::SystemAction(SystemAction::Lock),
            source: EntrySource::System,
        },
        AppEntry {
            id: "sys:sleep".to_string(),
            name: "Sleep".to_string(),
            subtitle: "Power Action".to_string(),
            launch: LaunchTarget::SystemAction(SystemAction::Sleep),
            source: EntrySource::System,
        },
        AppEntry {
            id: "sys:restart".to_string(),
            name: "Restart PC".to_string(),
            subtitle: "Power Action".to_string(),
            launch: LaunchTarget::SystemAction(SystemAction::Restart),
            source: EntrySource::System,
        },
        AppEntry {
            id: "sys:shutdown".to_string(),
            name: "Shut Down PC".to_string(),
            subtitle: "Power Action".to_string(),
            launch: LaunchTarget::SystemAction(SystemAction::Shutdown),
            source: EntrySource::System,
        },
    ]
}

/// Deduplicate entries by case-insensitive display name, keeping the highest-priority source.
pub fn deduplicate_entries(entries: Vec<AppEntry>) -> Vec<AppEntry> {
    let mut best: HashMap<String, AppEntry> = HashMap::new();
    for entry in entries {
        let key = entry.normalized_name();
        if key.is_empty() {
            continue;
        }
        match best.get(&key) {
            Some(prev) if prev.source.priority() >= entry.source.priority() => {}
            _ => {
                best.insert(key, entry);
            }
        }
    }
    let mut out: Vec<AppEntry> = best.into_values().collect();
    out.sort_by(|a, b| {
        a.normalized_name()
            .cmp(&b.normalized_name())
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_uninstall_and_help_junk() {
        assert!(is_junk_shortcut("Uninstall T3 Code (Beta)"));
        assert!(is_junk_shortcut("Readme"));
        assert!(is_junk_shortcut("Python 3.12 Help"));
        assert!(!is_junk_shortcut("RustDictate"));
        assert!(!is_junk_shortcut("1Password"));
    }

    #[test]
    fn deduplicates_by_priority() {
        let a = AppEntry {
            id: "apps:rustram".into(),
            name: "RustRAM".into(),
            subtitle: "Windows App".into(),
            launch: LaunchTarget::AppModelId("foo".into()),
            source: EntrySource::AppsFolder,
        };
        let b = AppEntry {
            id: "lnk:rustram".into(),
            name: "rustram".into(),
            subtitle: "Start Menu".into(),
            launch: LaunchTarget::Shortcut("C:\\rustram.lnk".into()),
            source: EntrySource::StartMenuUser,
        };
        let dedup = deduplicate_entries(vec![a, b]);
        assert_eq!(dedup.len(), 1);
        assert_eq!(dedup[0].source, EntrySource::StartMenuUser);
    }
}
