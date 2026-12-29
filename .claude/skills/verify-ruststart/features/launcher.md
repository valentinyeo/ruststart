# Start Menu Launcher, Search & Power Bar

## Scope
- `src/core/model.rs`
- `src/core/search.rs`
- `src/core/state.rs`
- `src/main.rs`

## User Flow
Press the Windows key or click the Windows taskbar Start button (Alt+Space is left free). Type to reduce installed Start Menu apps, UWP/PWA apps, Rust Tools, and Windows Settings pages in real time; press `Enter` to launch, `Ctrl+P` to pin/unpin, right-click to open location or uninstall, or click Files/Downloads/Settings/Power in the footer.

## Automated Proof
`verify.py` verifies `--version`, `--doctor`, `--self-test`, `--search` app-only reduction ranking against isolated seeded cache/state JSON, and confirms zero `SetTimer` polling loops and zero Explorer DLL injection exist across `src/` (audited for v0.4.4 dedicated Games tab alongside Apps & System tools, .url IconFile extraction, IShellItemImageFactory crisp icons for all UWP/Store/PWA AppsFolder apps, searchable Windows Settings pages, Start11 PopularData + UserAssist usage seeding, Alt+Space removed, dead AppsFolder path pruning, and right-click Uninstall).
