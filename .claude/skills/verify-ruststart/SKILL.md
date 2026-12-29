---
name: verify-ruststart
description: Drive the compiled ruststart binary end-to-end across CLI flags, search ranking, isolated state/cache loading, and static safety checks proving zero keyboard hooks and zero background polling timers.
---

# Verify ruststart

## Launch

Build on GitHub Actions (`ubuntu-latest` or `windows-latest`):

```sh
cargo build --release
```

Do not build locally on shared VPS hosts.

## Doctor

```sh
target/release/ruststart --doctor
```

Expected: exit code `0`, stdout containing `ok version=`, `hook_free=true`, and `explorer_injection=false`.

## Drive

```sh
python3 .claude/skills/verify-ruststart/scripts/verify.py --bin target/release/ruststart
```

The harness runs `--version`, `--doctor`, `--self-test`, and `--search` against an isolated `RUSTSTART_DIR` with seeded cache/state JSON, and scans `src/` to prove zero `WH_KEYBOARD_LL` hooks and zero `SetTimer` polling loops exist.

## Evidence

CI logs capture every assertion on both Linux and Windows runners.

## Cleanup

Temporary `RUSTSTART_DIR` folders are deleted in a `finally` block.
