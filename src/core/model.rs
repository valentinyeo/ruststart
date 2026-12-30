use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EntryKind {
    #[default]
    App,
    Game,
    SystemTool,
    Windows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EntrySource {
    RustTools,
    StartMenuUser,
    StartMenuCommon,
    Desktop,
    AppsFolder,
    System,
}

impl EntrySource {
    pub fn priority(self) -> u8 {
        match self {
            Self::StartMenuUser => 6,
            Self::StartMenuCommon => 5,
            Self::RustTools => 4,
            Self::Desktop => 3,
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
    Hibernate,
    Restart,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaunchTarget {
    Shortcut(String),
    AppModelId(String),
    Uri(String),
    SystemAction(SystemAction),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub launch: LaunchTarget,
    pub source: EntrySource,
    #[serde(default)]
    pub kind: EntryKind,
    #[serde(default)]
    pub icon_path: Option<String>,
    #[serde(default)]
    pub keywords: String,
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
        "install additional tools",
    ];
    if bad_prefixes.iter().any(|p| lower.starts_with(p)) {
        return true;
    }
    let bad_substrings = [
        "uninstall",
        "release notes",
        "module docs",
        "manuals (",
        "faqs",
        "support center",
        "documentation",
        " on the web",
        "reset preferences",
    ];
    if bad_substrings.iter().any(|s| lower.contains(s)) {
        return true;
    }
    lower.ends_with(" help") || lower.ends_with(" website") || lower.ends_with(".ini")
}

/// Classify whether an entry belongs in Apps, Games, Tools, or Windows (inbox apps & Settings).
pub fn classify_entry_kind(name: &str, folder: &str, target_or_aumid: Option<&str>) -> EntryKind {
    let nl = name.trim().to_ascii_lowercase();
    let fl = folder.trim().to_ascii_lowercase();

    // 1. Games first so game launchers/shortcuts (e.g. "Launch FORTNITE CMD", Steam, StarCraft II, C:\Games\...)
    // always land in the dedicated Games tab.
    let game_folders = [
        "steam",
        "battle.net",
        "blizzard",
        "epic games",
        "riot games",
        "ubisoft",
        "gog galaxy",
        "ea games",
        "origin",
        "starcraft",
        "games",
    ];
    if game_folders.iter().any(|f| fl == *f || fl.contains(f)) {
        return EntryKind::Game;
    }

    if let Some(tp) = target_or_aumid {
        let tpl = tp.trim().to_ascii_lowercase();
        let game_path_markers = [
            "\\games\\",
            "\\steam\\",
            "\\steamapps\\",
            "\\epic games\\",
            "\\battle.net\\",
            "\\blizzard\\",
            "\\starcraft",
            "\\riot games\\",
            "\\ubisoft\\",
            "\\gog galaxy\\",
            "\\ea games\\",
            "\\origin games\\",
            "\\xboxgames\\",
            "geforce now",
            "microsoft.gamingapp",
            "microsoft.xbox",
        ];
        if game_path_markers.iter().any(|m| tpl.contains(m)) {
            return EntryKind::Game;
        }
    }

    let game_name_hits = [
        "steam",
        "epic games",
        "battle.net",
        "geforce now",
        "fortnite",
        "starcraft",
        "age of empires",
        "minecraft",
        "valorant",
        "league of legends",
        "diablo",
        "overwatch",
        "world of warcraft",
        "counter-strike",
        "dota ",
        "rocket league",
        "cyberpunk",
        "elden ring",
        "baldur",
        "zelda",
        "solitaire",
        "xbox",
        "gog galaxy",
        "ubisoft connect",
        "ea app",
        "riot client",
        "farmville",
        "zynga",
        "vicelauncher",
        "artcraft launcher",
    ];
    if game_name_hits.iter().any(|g| nl.contains(g)) {
        return EntryKind::Game;
    }

    // 2. Tools & scripts (terminals, debuggers, admin tools, custom .bat/.ps1/.cmd scripts)
    let tool_folders = [
        "administrative tools",
        "system tools",
        "windows tools",
        "windows powershell",
        "startup",
        "optional",
        "battery charge limit",
        "tpfancontrol",
    ];
    if tool_folders.iter().any(|f| fl == *f || fl.contains(f)) {
        return EntryKind::SystemTool;
    }

    let tool_name_hits = [
        "administrative tools",
        "component services",
        "computer management",
        "local security policy",
        "odbc data sources",
        "registry editor",
        "resource monitor",
        "recovery drive",
        "recoverydrive",
        "system configuration",
        "system information",
        "memory diagnostic",
        "iscsi initiator",
        "security configuration",
        "windows defender firewall",
        "disk cleanup",
        "defragment",
        "event viewer",
        "task scheduler",
        "command prompt",
        "powershell",
        "windbg",
        "visual studio installer",
        "debugging terminal",
        "no uac",
        "charge to ",
        "bonsai start",
        "bonsai stop",
        "jellyfin on",
        "jellyfin off",
        "mcp relay",
        "idle (python",
        "node.js command prompt",
        "git cmd",
        "git bash",
        "git gui",
        "acpiecnl",
        "codex usage monitor",
        "tpfancontrol",
        "fan control",
    ];
    if nl == "run"
        || nl == "services"
        || nl == "service"
        || nl == "terminal"
        || nl == "windows terminal"
        || tool_name_hits.iter().any(|s| nl.contains(s))
    {
        return EntryKind::SystemTool;
    }

    if let Some(tp) = target_or_aumid {
        let tpl = tp.trim().to_ascii_lowercase();
        let script_exts = [".bat", ".cmd", ".ps1", ".vbs", ".js", ".msc", ".cpl"];
        if script_exts.iter().any(|ext| tpl.ends_with(ext)) {
            return EntryKind::SystemTool;
        }
        let fname = tpl.rsplit(['\\', '/']).next().unwrap_or("");
        let script_hosts = [
            "cmd.exe",
            "powershell.exe",
            "pwsh.exe",
            "wscript.exe",
            "cscript.exe",
            "mmc.exe",
            "rundll32.exe",
            "control.exe",
            "msiexec.exe",
        ];
        if script_hosts.contains(&fname) {
            return EntryKind::SystemTool;
        }
        if tpl.starts_with("microsoft.windbg_")
            || tpl.starts_with("microsoft.windowsterminal_")
            || tpl.starts_with("microsoft.visualstudio.installer")
        {
            return EntryKind::SystemTool;
        }
    }

    // 3. Built-in Windows / Microsoft inbox apps (Calculator, Notepad, Settings, Store, Photos, Paint, etc.)
    if let Some(tp) = target_or_aumid {
        let tpl = tp.trim().to_ascii_lowercase();
        let windows_aumid_prefixes = [
            "microsoft.windows",
            "microsoftwindows.",
            "windows.immersivecontrolpanel",
            "microsoft.sechealthui",
            "microsoft.paint",
            "microsoft.mspaint",
            "microsoft.screensketch",
            "microsoft.microsoftstickynotes",
            "microsoft.gethelp",
            "microsoft.yourphone",
            "microsoft.bingweather",
            "microsoft.zunemusic",
            "microsoft.zunevideo",
            "microsoft.todos",
            "microsoft.copilot",
            "microsoft.microsoftedge",
            "clipchamp.clipchamp",
        ];
        if windows_aumid_prefixes.iter().any(|p| tpl.starts_with(p)) {
            return EntryKind::Windows;
        }
    }

    let windows_exact_names = [
        "calculator",
        "notepad",
        "paint",
        "photos",
        "snipping tool",
        "clock",
        "camera",
        "settings",
        "microsoft store",
        "sound recorder",
        "voice recorder",
        "media player",
        "windows media player",
        "sticky notes",
        "weather",
        "clipchamp",
        "feedback hub",
        "get help",
        "get started",
        "tips",
        "phone link",
        "quick assist",
        "click to do",
        "copilot",
        "file explorer",
        "control panel",
        "task manager",
        "character map",
        "remote desktop connection",
        "microsoft edge",
        "onedrive",
        "windows backup",
        "windows security",
        "windows tools",
    ];
    if windows_exact_names.contains(&nl.as_str())
        || fl == "accessories"
        || fl == "accessibility"
        || fl == "windows accessories"
    {
        return EntryKind::Windows;
    }

    EntryKind::App
}

pub fn builtin_system_entries() -> Vec<AppEntry> {
    vec![
        AppEntry {
            id: "sys:settings".to_string(),
            name: "Settings".to_string(),
            subtitle: "Windows System".to_string(),
            launch: LaunchTarget::SystemAction(SystemAction::Settings),
            source: EntrySource::System,
            kind: EntryKind::SystemTool,
            icon_path: None,
            keywords: "windows settings control panel preferences".to_string(),
        },
        AppEntry {
            id: "sys:explorer".to_string(),
            name: "File Explorer".to_string(),
            subtitle: "Windows System".to_string(),
            launch: LaunchTarget::SystemAction(SystemAction::Explorer),
            source: EntrySource::System,
            kind: EntryKind::SystemTool,
            icon_path: None,
            keywords: "files folders explorer".to_string(),
        },
        AppEntry {
            id: "sys:taskmgr".to_string(),
            name: "Task Manager".to_string(),
            subtitle: "Windows System".to_string(),
            launch: LaunchTarget::SystemAction(SystemAction::TaskManager),
            source: EntrySource::System,
            kind: EntryKind::SystemTool,
            icon_path: None,
            keywords: "processes cpu ram performance task manager".to_string(),
        },
        AppEntry {
            id: "sys:terminal".to_string(),
            name: "Windows Terminal".to_string(),
            subtitle: "Windows System".to_string(),
            launch: LaunchTarget::SystemAction(SystemAction::Terminal),
            source: EntrySource::System,
            kind: EntryKind::SystemTool,
            icon_path: None,
            keywords: "console shell terminal".to_string(),
        },
    ]
}

pub fn windows_settings_entries() -> Vec<AppEntry> {
    let items: &[(&str, &str, &str, &str)] = &[
        (
            "windowsupdate",
            "Windows Update",
            "ms-settings:windowsupdate",
            "windows update check for updates patches system update",
        ),
        (
            "appsfeatures",
            "Add or remove programs",
            "ms-settings:appsfeatures",
            "remove program uninstall apps installed apps features appwiz",
        ),
        (
            "defaultapps",
            "Default apps",
            "ms-settings:defaultapps",
            "default apps browser email file associations",
        ),
        (
            "startupapps",
            "Startup Apps",
            "ms-settings:startupapps",
            "startup apps boot autostart login programs",
        ),
        (
            "display",
            "Display settings",
            "ms-settings:display",
            "display monitor screen resolution scale refresh rate night light brightness",
        ),
        (
            "sound",
            "Sound settings",
            "ms-settings:sound",
            "sound audio volume microphone speaker output input mixer",
        ),
        (
            "bluetooth",
            "Bluetooth & devices",
            "ms-settings:bluetooth",
            "bluetooth devices headphones pair wireless",
        ),
        (
            "wifi",
            "Wi-Fi settings",
            "ms-settings:network-wifi",
            "wifi wi-fi wireless internet network",
        ),
        (
            "network",
            "Network & internet",
            "ms-settings:network-status",
            "network internet ethernet ip dns connection",
        ),
        (
            "vpn",
            "VPN settings",
            "ms-settings:network-vpn",
            "vpn tunnel wireguard private network",
        ),
        (
            "proxy",
            "Proxy settings",
            "ms-settings:network-proxy",
            "proxy server network",
        ),
        (
            "powersleep",
            "Power & battery",
            "ms-settings:powersleep",
            "power battery sleep screen timeout lid energy",
        ),
        (
            "storage",
            "Storage settings",
            "ms-settings:storagesense",
            "storage disk space cleanup drive",
        ),
        (
            "printers",
            "Printers & scanners",
            "ms-settings:printers",
            "printers scanners print device",
        ),
        (
            "mouse",
            "Mouse settings",
            "ms-settings:mousetouchpad",
            "mouse pointer cursor scroll speed sensitivity",
        ),
        (
            "touchpad",
            "Touchpad settings",
            "ms-settings:devices-touchpad",
            "touchpad trackpad gestures",
        ),
        (
            "typing",
            "Keyboard & typing",
            "ms-settings:typing",
            "keyboard typing autocorrect spell check",
        ),
        (
            "colors",
            "Colors & theme",
            "ms-settings:colors",
            "dark mode light mode theme accent colors personalization",
        ),
        (
            "taskbar",
            "Taskbar settings",
            "ms-settings:taskbar",
            "taskbar auto hide start button system tray",
        ),
        (
            "background",
            "Background & wallpaper",
            "ms-settings:personalization-background",
            "wallpaper background desktop picture",
        ),
        (
            "lockscreen",
            "Lock screen",
            "ms-settings:lockscreen",
            "lock screen screensaver",
        ),
        (
            "notifications",
            "Notifications",
            "ms-settings:notifications",
            "notifications do not disturb focus assist alerts",
        ),
        (
            "clipboard",
            "Clipboard settings",
            "ms-settings:clipboard",
            "clipboard history copy paste sync",
        ),
        (
            "dateandtime",
            "Date & time",
            "ms-settings:dateandtime",
            "date time clock timezone sync",
        ),
        (
            "regionlanguage",
            "Language & region",
            "ms-settings:regionlanguage",
            "language region keyboard layout locale",
        ),
        (
            "privacy",
            "Privacy & security",
            "ms-settings:privacy",
            "privacy security permissions camera microphone location",
        ),
        (
            "windowsdefender",
            "Windows Security",
            "ms-settings:windowsdefender",
            "windows security defender antivirus firewall virus",
        ),
        (
            "signinoptions",
            "Accounts & sign-in",
            "ms-settings:signinoptions",
            "accounts sign in password pin windows hello user",
        ),
        (
            "about",
            "About your PC",
            "ms-settings:about",
            "about pc specs ram cpu windows version rename computer",
        ),
        (
            "developers",
            "For developers",
            "ms-settings:developers",
            "developer mode sudo terminal settings",
        ),
        (
            "multitasking",
            "Multitasking",
            "ms-settings:multitasking",
            "multitasking snap windows alt tab virtual desktop",
        ),
        (
            "recovery",
            "Recovery",
            "ms-settings:recovery",
            "recovery reset pc startup repair",
        ),
    ];
    items
        .iter()
        .map(|(slug, name, uri, kw)| AppEntry {
            id: format!("settings:{slug}"),
            name: (*name).to_string(),
            subtitle: "Windows Settings".to_string(),
            launch: LaunchTarget::Uri((*uri).to_string()),
            source: EntrySource::System,
            kind: EntryKind::Windows,
            icon_path: None,
            keywords: (*kw).to_string(),
        })
        .collect()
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
    fn filters_uninstall_and_docs_junk() {
        assert!(is_junk_shortcut("Uninstall T3 Code (Beta)"));
        assert!(is_junk_shortcut("Git Release Notes"));
        assert!(is_junk_shortcut("Python 3.14 Module Docs (64-bit)"));
        assert!(is_junk_shortcut("Steam Support Center"));
        assert!(is_junk_shortcut("TPFanControl on the Web"));
        assert!(is_junk_shortcut("edit TPFancontrol.ini"));
        assert!(is_junk_shortcut("VLC media player - reset preferences and cache files"));
        assert!(!is_junk_shortcut("RustDictate"));
        assert!(!is_junk_shortcut("1Password"));
    }

    #[test]
    fn classifies_system_tools_and_scripts_separately_from_user_apps() {
        assert_eq!(
            classify_entry_kind("Component Services", "Administrative Tools", None),
            EntryKind::SystemTool
        );
        assert_eq!(
            classify_entry_kind("Bonsai Start", "Start Menu", Some("C:\\Windows\\System32\\cmd.exe")),
            EntryKind::SystemTool
        );
        assert_eq!(
            classify_entry_kind("Custom Script", "Start Menu", Some("C:\\scripts\\run.ps1")),
            EntryKind::SystemTool
        );
        assert_eq!(
            classify_entry_kind("Postbox", "Start Menu", Some("C:\\Users\\valen\\AppData\\Local\\Postbox\\postbox.exe")),
            EntryKind::App
        );
        assert_eq!(
            classify_entry_kind("Google Chrome", "All Programs", Some("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe")),
            EntryKind::App
        );
        assert_eq!(
            classify_entry_kind("Launch FORTNITE CMD", "All Programs", Some("C:\\Program Files\\Epic Games\\Fortnite\\FortniteGame\\Binaries\\Win64\\FortniteClient.exe")),
            EntryKind::Game
        );
        assert_eq!(
            classify_entry_kind("fritchii", "Start Menu", Some("C:\\Games\\Legend of Zelda - Ocarina of Time\\fritchii.exe")),
            EntryKind::Game
        );
        assert_eq!(
            classify_entry_kind("Age of Empires II Definitive Edition", "Steam", None),
            EntryKind::Game
        );
        assert_eq!(
            classify_entry_kind("Gratitude games", "Chrome Apps", Some("C:\\Program Files\\Google\\Chrome\\Application\\chrome_proxy.exe")),
            EntryKind::App
        );
        assert_eq!(
            classify_entry_kind("Calculator", "App", Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App")),
            EntryKind::Windows
        );
        assert_eq!(
            classify_entry_kind("Notepad", "App", Some("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App")),
            EntryKind::Windows
        );
        assert_eq!(
            classify_entry_kind("Notepad++", "All Programs", Some("C:\\Program Files\\Notepad++\\notepad++.exe")),
            EntryKind::App
        );
        assert_eq!(
            classify_entry_kind("TPFanControl", "TPFanControl", Some("C:\\Program Files\\TPFanControl\\TPFanControl.exe")),
            EntryKind::SystemTool
        );
        assert_eq!(
            classify_entry_kind("Fan Control (TPFanControl)", "Start Menu", Some("C:\\Program Files\\TPFanControl\\TPFanControl.exe")),
            EntryKind::SystemTool
        );
    }

    #[test]
    fn deduplicates_by_priority() {
        let a = AppEntry {
            id: "apps:rustram".into(),
            name: "RustRAM".into(),
            subtitle: "Windows App".into(),
            launch: LaunchTarget::AppModelId("foo".into()),
            source: EntrySource::AppsFolder,
            kind: EntryKind::App,
            icon_path: None,
            keywords: String::new(),
        };
        let b = AppEntry {
            id: "lnk:rustram".into(),
            name: "rustram".into(),
            subtitle: "Start Menu".into(),
            launch: LaunchTarget::Shortcut("C:\\rustram.lnk".into()),
            source: EntrySource::StartMenuUser,
            kind: EntryKind::App,
            icon_path: None,
            keywords: String::new(),
        };
        let dedup = deduplicate_entries(vec![a, b]);
        assert_eq!(dedup.len(), 1);
        assert_eq!(dedup[0].source, EntrySource::StartMenuUser);
    }
}
