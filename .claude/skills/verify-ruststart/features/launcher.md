# Start Menu Launcher, Search & Power Bar

## Scope
- `src/core/model.rs`
- `src/core/search.rs`
- `src/core/state.rs`
- `src/main.rs`

## User Flow
Press the Windows key or click the Windows taskbar Start button (Alt+Space is left free). Type to reduce installed Start Menu apps, UWP/PWA apps, Rust Tools, and Windows Settings pages in real time; press `Enter` to launch, `Ctrl+P` to pin/unpin, right-click to open location or uninstall, or click Files/Downloads/Settings/Power in the footer.

## Automated Proof
`verify.py` verifies `--version`, `--doctor`, `--self-test`, `--search` app-only reduction ranking against isolated seeded cache/state JSON, and confirms zero `SetTimer` polling loops and zero Explorer DLL injection exist across `src/` (audited for v0.4.5 4-tab split Apps | Games | Tools | Windows with right-aligned match counter, idle working-set RAM trim on hide, .url IconFile extraction, IShellItemImageFactory crisp icons, searchable Windows Settings pages, Start11 PopularData usage seeding, Alt+Space removed, and right-click Uninstall).
