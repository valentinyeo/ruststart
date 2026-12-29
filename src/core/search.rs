use crate::core::model::{AppEntry, EntryKind, EntrySource};
use crate::core::state::LauncherState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewTab {
    Apps,
    Games,
    SystemTools,
    Windows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    MostUsed,
    Alphabetical,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedEntry {
    pub index: usize,
    pub score: i32,
    pub is_pinned: bool,
}

fn word_initials(text: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = true;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            if prev_sep || ch.is_uppercase() {
                for lc in ch.to_lowercase() {
                    out.push(lc);
                }
            }
            prev_sep = false;
        } else {
            prev_sep = true;
        }
    }
    out
}

fn score_single_token(token: &str, name_orig: &str, name_lower: &str) -> Option<i32> {
    if name_lower == token {
        return Some(10_000);
    }
    if name_lower.starts_with(token) {
        let len_pen = ((name_lower.len().saturating_sub(token.len())).min(60) as i32) * 8;
        return Some(6_500 - len_pen);
    }
    for word in name_lower.split(|c: char| !c.is_alphanumeric()) {
        if !word.is_empty() && word.starts_with(token) {
            return Some(4_600);
        }
    }
    let initials = word_initials(name_orig);
    if token.len() >= 2 && !initials.is_empty() && initials.starts_with(token) {
        return Some(3_900);
    }
    if let Some(pos) = name_lower.find(token) {
        let pen = (pos.min(40) as i32) * 15;
        return Some(2_800 - pen);
    }
    None
}

/// Strict name-only reduction filter: every whitespace-separated query token must match
/// the entry's name (exact, prefix, word prefix, acronym, or contiguous substring).
pub fn score_match(query: &str, name: &str, _subtitle: &str) -> Option<i32> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let nl = name.trim().to_ascii_lowercase();
    if nl.is_empty() {
        return None;
    }
    if let Some(full) = score_single_token(&q, name, &nl) {
        return Some(full);
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    if tokens.len() <= 1 {
        return None;
    }
    let mut total = 0i32;
    for tok in tokens {
        total += score_single_token(tok, name, &nl)?;
    }
    Some(total / 2)
}

/// Reduction filter that matches entry name first, and falls back to explicit keywords
/// (used for built-in Windows Settings aliases like "remove program" -> "Add or remove programs").
pub fn score_match_with_keywords(query: &str, name: &str, keywords: &str) -> Option<i32> {
    if let Some(s) = score_match(query, name, "") {
        return Some(s);
    }
    let kw = keywords.trim();
    if kw.is_empty() {
        return None;
    }
    score_match(query, kw, "").map(|s| (s * 3) / 4)
}

pub fn rank_entries(
    entries: &[AppEntry],
    query: &str,
    state: &LauncherState,
    tab: ViewTab,
    order: SortOrder,
) -> Vec<RankedEntry> {
    let trimmed = query.trim();
    let mut ranked = Vec::with_capacity(entries.len());

    for (index, entry) in entries.iter().enumerate() {
        // When browsing (empty search), strictly separate Apps from System tools & Settings.
        // When actively searching, search across Apps, System tools, and Windows Settings together.
        if trimmed.is_empty() {
            if entry.source == EntrySource::System && tab == ViewTab::Apps {
                continue;
            }
            let matches_tab = match tab {
                ViewTab::Apps => entry.kind == EntryKind::App,
                ViewTab::Games => entry.kind == EntryKind::Game,
                ViewTab::SystemTools => entry.kind == EntryKind::SystemTool,
                ViewTab::Windows => entry.kind == EntryKind::Windows,
            };
            if !matches_tab {
                continue;
            }
        }
        let is_pinned = state.is_pinned(&entry.id);
        let launches = state.launch_count(&entry.id).min(500_000) as i32;
        let base_score = if trimmed.is_empty() {
            match order {
                SortOrder::MostUsed => {
                    let pin_boost = if is_pinned { 1_000_000 } else { 0 };
                    pin_boost + launches
                }
                SortOrder::Alphabetical => 0,
            }
        } else {
            let Some(m) = score_match_with_keywords(trimmed, &entry.name, &entry.keywords) else {
                continue;
            };
            let pin_boost = if is_pinned { 400 } else { 0 };
            let app_boost = if entry.kind == EntryKind::App { 150 } else { 0 };
            m + pin_boost + app_boost + state.frecency_bonus(&entry.id)
        };
        ranked.push(RankedEntry {
            index,
            score: base_score,
            is_pinned,
        });
    }

    #[cfg(feature = "break-invariant")]
    {
        ranked.sort_by(|a, b| a.score.cmp(&b.score));
    }
    #[cfg(not(feature = "break-invariant"))]
    {
        ranked.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| {
                    state
                        .last_used(&entries[b.index].id)
                        .cmp(&state.last_used(&entries[a.index].id))
                })
                .then_with(|| {
                    entries[a.index]
                        .normalized_name()
                        .cmp(&entries[b.index].normalized_name())
                })
                .then_with(|| a.index.cmp(&b.index))
        });
    }

    ranked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{EntrySource, LaunchTarget};

    fn app(id: &str, name: &str) -> AppEntry {
        AppEntry {
            id: id.into(),
            name: name.into(),
            subtitle: "App".into(),
            launch: LaunchTarget::Shortcut(format!("C:\\{id}.lnk")),
            source: EntrySource::StartMenuUser,
            kind: EntryKind::App,
            icon_path: None,
            keywords: String::new(),
        }
    }

    #[test]
    fn apps_tab_excludes_system_tools_and_system_tab_shows_them() {
        let entries = vec![
            app("a", "Postbox"),
            AppEntry {
                id: "g".into(),
                name: "StarCraft II".into(),
                subtitle: "StarCraft II".into(),
                launch: LaunchTarget::Shortcut("C:\\sc2.lnk".into()),
                source: EntrySource::StartMenuCommon,
                kind: EntryKind::Game,
                icon_path: None,
                keywords: String::new(),
            },
            AppEntry {
                id: "b".into(),
                name: "Component Services".into(),
                subtitle: "Administrative Tools".into(),
                launch: LaunchTarget::Shortcut("C:\\cs.lnk".into()),
                source: EntrySource::StartMenuCommon,
                kind: EntryKind::SystemTool,
                icon_path: None,
                keywords: String::new(),
            },
            AppEntry {
                id: "w".into(),
                name: "Calculator".into(),
                subtitle: "App".into(),
                launch: LaunchTarget::AppModelId("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into()),
                source: EntrySource::AppsFolder,
                kind: EntryKind::Windows,
                icon_path: None,
                keywords: String::new(),
            },
        ];
        let st = LauncherState::default();
        let apps_only = rank_entries(&entries, "", &st, ViewTab::Apps, SortOrder::MostUsed);
        assert_eq!(apps_only.len(), 1);
        assert_eq!(entries[apps_only[0].index].name, "Postbox");

        let games_only = rank_entries(&entries, "", &st, ViewTab::Games, SortOrder::MostUsed);
        assert_eq!(games_only.len(), 1);
        assert_eq!(entries[games_only[0].index].name, "StarCraft II");

        let sys_only = rank_entries(&entries, "", &st, ViewTab::SystemTools, SortOrder::MostUsed);
        assert_eq!(sys_only.len(), 1);
        assert_eq!(entries[sys_only[0].index].name, "Component Services");

        let win_only = rank_entries(&entries, "", &st, ViewTab::Windows, SortOrder::MostUsed);
        assert_eq!(win_only.len(), 1);
        assert_eq!(entries[win_only[0].index].name, "Calculator");
    }

    #[test]
    fn searching_finds_windows_settings_pages_even_from_apps_tab() {
        let mut entries = vec![app("chrome", "Google Chrome")];
        entries.extend(crate::core::model::windows_settings_entries());
        let st = LauncherState::default();

        // Empty query on Apps tab must not show Settings pages
        let browse = rank_entries(&entries, "", &st, ViewTab::Apps, SortOrder::MostUsed);
        assert_eq!(browse.len(), 1);
        assert_eq!(entries[browse[0].index].name, "Google Chrome");

        // Searching "windows update" finds Windows Update at #1
        let wu = rank_entries(&entries, "windows update", &st, ViewTab::Apps, SortOrder::MostUsed);
        assert!(!wu.is_empty());
        assert_eq!(entries[wu[0].index].name, "Windows Update");

        // Searching "remove program" finds Add or remove programs at #1
        let rp = rank_entries(&entries, "remove program", &st, ViewTab::Apps, SortOrder::MostUsed);
        assert!(!rp.is_empty());
        assert_eq!(entries[rp[0].index].name, "Add or remove programs");
    }

    #[test]
    fn most_used_places_pinned_then_highest_count_first() {
        let entries = vec![app("a", "Alpha"), app("b", "Beta"), app("c", "Gamma")];
        let mut st = LauncherState::default();
        st.toggle_pin("c");
        st.record_launch("b", 100);
        let out = rank_entries(&entries, "", &st, ViewTab::Apps, SortOrder::MostUsed);
        assert_eq!(entries[out[0].index].id, "c");
        assert_eq!(entries[out[1].index].id, "b");
        assert_eq!(entries[out[2].index].id, "a");
    }
}
