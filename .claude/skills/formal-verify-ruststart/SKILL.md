---
name: formal-verify-ruststart
description: Property-based formal verification for ruststart search ranking order, deduplication uniqueness, pin involution, monotonic frecency, and junk shortcut filtering.
---

# Formal Verification for ruststart

## Covered Properties

1. **Descending score invariant (`src/core/search.rs`):** Across 512 generated app catalogs and queries, `rank_entries` always returns entries strictly sorted descending by score with every index in bounds.
2. **Name uniqueness (`src/core/model.rs`):** Across 512 random catalogs, `deduplicate_entries` never emits duplicate case-insensitive app names.
3. **Pin involution & monotonic frecency (`src/core/state.rs`):** Toggling a pin twice restores the original state, and repeated launches monotonically increase frecency bonus without overflow.
4. **Junk filter (`src/core/model.rs`):** `Uninstall *` shortcuts are always filtered out.

## How to Run

On GitHub Actions (never on shared VPS hosts):

```sh
cargo test --test formal_invariants
python3 .claude/skills/formal-verify-ruststart/scripts/check-mutation.py
```

## Coverage Record

- Files: `src/core/model.rs`, `src/core/search.rs`, `src/core/state.rs`
- Sync status: verified for v0.4.4 EntryKind::Game dedicated Games tab alongside Apps & SystemTool, pure name-only score_match + score_match_with_keywords for Windows Settings, Start11 PopularData usage seeding, Most Used + A-Z sort, and descending score invariant
