use crate::core::model::{AppEntry, EntrySource};
use crate::core::state::LauncherState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewTab {
    Home,
    AllApps,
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

/// Strict app-name reduction filter: every whitespace-separated query token must match
/// the app's name (exact, prefix, word prefix, acronym, or contiguous substring).
/// Never matches subtitles or scattered unrelated characters.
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

pub fn rank_entries(
    entries: &[AppEntry],
    query: &str,
    state: &LauncherState,
    tab: ViewTab,
) -> Vec<RankedEntry> {
    let trimmed = query.trim();
    let mut ranked = Vec::with_capacity(entries.len());

    for (index, entry) in entries.iter().enumerate() {
        // Apps-only reduction: exclude system power actions from app grid and search.
        if entry.source == EntrySource::System {
            continue;
        }
        let is_pinned = state.is_pinned(&entry.id);
        let launches = state.launch_count(&entry.id).min(500_000) as i32;
        let base_score = if trimmed.is_empty() {
            match tab {
                ViewTab::Home => {
                    let pin_boost = if is_pinned { 1_000_000 } else { 0 };
                    pin_boost + launches
                }
                ViewTab::AllApps => 0,
            }
        } else {
            let Some(m) = score_match(trimmed, &entry.name, &entry.subtitle) else {
                continue;
            };
            let pin_boost = if is_pinned { 400 } else { 0 };
            m + pin_boost + state.frecency_bonus(&entry.id)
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
    use crate::core::model::{EntrySource, LaunchTarget, SystemAction};

    fn entry(id: &str, name: &str) -> AppEntry {
        AppEntry {
            id: id.into(),
            name: name.into(),
            subtitle: "App".into(),
            launch: LaunchTarget::Shortcut(format!("C:\\{id}.lnk")),
            source: EntrySource::StartMenuUser,
        }
    }

    #[test]
    fn exact_beats_prefix_beats_acronym_beats_substring_and_rejects_noise() {
        let exact = score_match("chrome", "Chrome", "Browser").unwrap();
        let prefix = score_match("chrome", "Chrome Canary", "Browser").unwrap();
        let acronym = score_match("wt", "Windows Terminal", "System").unwrap();
        let sub = score_match("dict", "RustDictate", "Rust Tools").unwrap();
        assert!(exact > prefix);
        assert!(prefix > acronym);
        assert!(acronym > sub);
        assert!(score_match("chrm", "Chrome", "Browser").is_none());
        assert!(score_match("browser", "Chrome", "Browser").is_none());
    }

    #[test]
    fn search_excludes_system_power_entries() {
        let entries = vec![
            entry("a", "Sleep Timer App"),
            AppEntry {
                id: "sys:sleep".into(),
                name: "Sleep".into(),
                subtitle: "Power Action".into(),
                launch: LaunchTarget::SystemAction(SystemAction::Sleep),
                source: EntrySource::System,
            },
        ];
        let st = LauncherState::default();
        let out = rank_entries(&entries, "sleep", &st, ViewTab::Home);
        assert_eq!(out.len(), 1);
        assert_eq!(entries[out[0].index].id, "a");
    }

    #[test]
    fn home_tab_places_pinned_then_frequent_first() {
        let entries = vec![
            entry("a", "Alpha"),
            entry("b", "Beta"),
            entry("c", "Gamma"),
        ];
        let mut st = LauncherState::default();
        st.toggle_pin("c");
        st.record_launch("b", 100);
        let out = rank_entries(&entries, "", &st, ViewTab::Home);
        assert_eq!(entries[out[0].index].id, "c");
        assert_eq!(entries[out[1].index].id, "b");
        assert_eq!(entries[out[2].index].id, "a");
    }
}
