# Start Menu Launcher, Search & Power Bar

## Scope
- `src/core/model.rs`
- `src/core/search.rs`
- `src/core/state.rs`
- `src/main.rs`

## User Flow
Press the Windows key or click the Windows taskbar Start button (Alt+Space is left free). Type to reduce installed Start Menu apps, UWP/PWA apps, Rust Tools, and Windows Settings pages in real time; press `Enter` to launch, `Ctrl+P` to pin/unpin, right-click to open location or uninstall, or click Files/Downloads/Settings/Power in the footer.

## Automated Proof
`verify.py` verifies `--version`, `--doctor`, `--self-test`, `--search` app-only reduction ranking against isolated seeded cache/state JSON, and confirms zero `SetTimer` polling loops and zero Explorer DLL injection exist across `src/` (audited for v0.4.8 zero-CPU kernel Start Menu folder watcher via FindFirstChangeNotificationW + 5-min stale open refresh for Store apps, TPFanControl in Tools, duplicate zero-arg .exe dedup, Hibernate, instant focus/Esc/click-outside, first-tap arrows, 4-tab split, and idle RAM trim).
