use crate::core::model::AppEntry;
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

fn fuzzy_subsequence_score(needle: &str, haystack: &str) -> Option<i32> {
    let mut h_chars = haystack.chars().enumerate();
    let mut prev_idx: Option<usize> = None;
    let mut score = 800i32;

    for nch in needle.chars() {
        let mut matched = None;
        for (idx, hch) in h_chars.by_ref() {
            if hch == nch {
                matched = Some(idx);
                break;
            }
        }
        let idx = matched?;
        if let Some(p) = prev_idx {
            if idx == p + 1 {
                score += 90;
            } else {
                let gap = (idx - p - 1).min(20) as i32;
                score -= gap * 12;
            }
        } else if idx == 0 {
            score += 150;
        }
        prev_idx = Some(idx);
    }
    Some(score.max(100))
}

/// Score a case-insensitive query against an app's name and subtitle.
pub fn score_match(query: &str, name: &str, subtitle: &str) -> Option<i32> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let nl = name.trim().to_ascii_lowercase();
    if nl == q {
        return Some(10_000);
    }
    if nl.starts_with(&q) {
        let len_pen = ((nl.len().saturating_sub(q.len())).min(60) as i32) * 8;
        return Some(6_500 - len_pen);
    }
    for word in nl.split(|c: char| !c.is_alphanumeric()) {
        if !word.is_empty() && word.starts_with(&q) {
            return Some(4_600);
        }
    }
    let initials = word_initials(name);
    if !initials.is_empty() && initials.starts_with(&q) {
        return Some(3_900);
    }
    if let Some(pos) = nl.find(&q) {
        let pen = (pos.min(40) as i32) * 15;
        return Some(2_800 - pen);
    }
    if let Some(fz) = fuzzy_subsequence_score(&q, &nl) {
        return Some(fz);
    }
    let sl = subtitle.trim().to_ascii_lowercase();
    if sl.contains(&q) {
        return Some(250);
    }
    None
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
        let is_pinned = state.is_pinned(&entry.id);
        let base_score = if trimmed.is_empty() {
            match tab {
                ViewTab::Home => {
                    let pin_boost = if is_pinned { 50_000 } else { 0 };
                    let freq = state.frecency_bonus(&entry.id);
                    pin_boost + freq
                }
                ViewTab::AllApps => {
                    if is_pinned {
                        10
                    } else {
                        0
                    }
                }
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
    fn exact_beats_prefix_beats_acronym_beats_fuzzy() {
        let exact = score_match("chrome", "Chrome", "Browser").unwrap();
        let prefix = score_match("chrome", "Chrome Canary", "Browser").unwrap();
        let acronym = score_match("wt", "Windows Terminal", "System").unwrap();
        let fuzzy = score_match("chrm", "Chrome", "Browser").unwrap();
        assert!(exact > prefix);
        assert!(prefix > acronym);
        assert!(acronym > fuzzy);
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
