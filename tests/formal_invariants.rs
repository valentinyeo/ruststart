use proptest::prelude::*;
use ruststart::core::model::{
    deduplicate_entries, is_junk_shortcut, AppEntry, EntryKind, EntrySource, LaunchTarget,
};
use ruststart::core::search::{rank_entries, SortOrder, ViewTab};
use ruststart::core::state::LauncherState;

fn arb_source() -> impl Strategy<Value = EntrySource> {
    prop_oneof![
        Just(EntrySource::RustTools),
        Just(EntrySource::StartMenuUser),
        Just(EntrySource::StartMenuCommon),
        Just(EntrySource::Desktop),
        Just(EntrySource::AppsFolder),
        Just(EntrySource::System),
    ]
}

fn arb_kind() -> impl Strategy<Value = EntryKind> {
    prop_oneof![
        Just(EntryKind::App),
        Just(EntryKind::Game),
        Just(EntryKind::SystemTool),
        Just(EntryKind::Windows),
    ]
}

fn arb_entry() -> impl Strategy<Value = AppEntry> {
    (
        "[a-z]{1,8}",
        "[A-Za-z0-9 ]{1,16}",
        "[A-Za-z ]{1,12}",
        arb_source(),
        arb_kind(),
    )
        .prop_map(|(id, name, subtitle, source, kind)| AppEntry {
            id: format!("id:{id}"),
            name,
            subtitle,
            launch: LaunchTarget::Shortcut(format!("C:\\{id}.lnk")),
            source,
            kind,
            icon_path: None,
            keywords: String::new(),
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn ranked_results_are_always_sorted_descending_by_score(
        entries in prop::collection::vec(arb_entry(), 0..32),
        query in "[a-zA-Z0-9]{0,5}",
        pin_first in any::<bool>(),
    ) {
        let dedup = deduplicate_entries(entries);
        let mut st = LauncherState::default();
        if pin_first {
            if let Some(first) = dedup.first() {
                st.toggle_pin(&first.id);
            }
        }
        let ranked = rank_entries(&dedup, &query, &st, ViewTab::Apps, SortOrder::MostUsed);
        for w in ranked.windows(2) {
            prop_assert!(
                w[0].score >= w[1].score,
                "rank_entries violated descending score invariant: {} < {}",
                w[0].score,
                w[1].score
            );
        }
        for r in &ranked {
            prop_assert!(r.index < dedup.len());
            if query.trim().is_empty() {
                prop_assert_eq!(dedup[r.index].kind, EntryKind::App);
            }
        }
    }

    #[test]
    fn deduplicate_entries_never_emits_duplicate_names(
        entries in prop::collection::vec(arb_entry(), 0..32)
    ) {
        let dedup = deduplicate_entries(entries);
        let mut seen = std::collections::HashSet::new();
        for e in &dedup {
            let k = e.normalized_name();
            prop_assert!(!k.is_empty());
            prop_assert!(seen.insert(k), "duplicate normalized name survived deduplication");
        }
    }

    #[test]
    fn toggle_pin_involution_and_monotonic_frecency(
        id in "[a-z]{1,10}",
        launches in 0u32..80u32,
    ) {
        let mut st = LauncherState::default();
        let p1 = st.toggle_pin(&id);
        prop_assert!(p1);
        prop_assert!(st.is_pinned(&id));
        let p2 = st.toggle_pin(&id);
        prop_assert!(!p2);
        prop_assert!(!st.is_pinned(&id));

        let mut prev_bonus = -1;
        for i in 0..launches {
            st.record_launch(&id, u64::from(i));
            let b = st.frecency_bonus(&id);
            prop_assert!(b >= prev_bonus);
            prev_bonus = b;
        }
        prop_assert_eq!(st.launch_count(&id), launches);
    }

    #[test]
    fn uninstall_shortcuts_are_always_filtered(suffix in "[A-Za-z0-9 ]{0,12}") {
        let name = format!("Uninstall {suffix}");
        prop_assert!(is_junk_shortcut(&name));
    }
}
