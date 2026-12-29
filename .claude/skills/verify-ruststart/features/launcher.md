# Start Menu Launcher, Search & Power Bar

## Scope
- `src/core/model.rs`
- `src/core/search.rs`
- `src/core/state.rs`
- `src/main.rs`

## User Flow
Press the Windows key, click the Windows taskbar Start button, press `Alt+Space`, or click the tray icon. Type to reduce installed Start Menu apps, UWP/PWA apps, and Rust Tools in real time; press `Enter` to launch, `Ctrl+P` to pin/unpin, or click Files/Downloads/Settings/Power in the footer.

## Automated Proof
`verify.py` verifies `--version`, `--doctor`, `--self-test`, `--search` app-only reduction ranking against isolated seeded cache/state JSON, and confirms zero `SetTimer` polling loops and zero Explorer DLL injection exist across `src/` (audited for v0.4.1 UTF-8 .ps1 file indexer resolving all .lnk target icons, dead shortcuts, UWP apps, and UserAssist counts cleanly).
