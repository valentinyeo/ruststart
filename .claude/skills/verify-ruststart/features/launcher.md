# Start Menu Launcher, Search & Power Bar

## Scope
- `src/core/model.rs`
- `src/core/search.rs`
- `src/core/state.rs`
- `src/main.rs`

## User Flow
Press `Alt+Space`, click the taskbar-pinned `ruststart.exe`, or click the tray icon. Type to filter installed Start Menu apps, UWP/PWA apps, and Rust Tools instantly; press `Enter` to launch, `Ctrl+P` to pin/unpin, `Tab` to switch Home/All Apps, or click Settings/Files/Lock/Sleep/Restart/Shut Down in the footer.

## Automated Proof
`verify.py` verifies `--version`, `--doctor`, `--self-test`, `--search` app-only reduction ranking against isolated seeded cache/state JSON, and confirms zero `WH_KEYBOARD_LL` hooks and zero `SetTimer` polling loops exist across `src/` (audited for v0.2.0 Start11 6-column icon grid, background icon preloading, and instant app-only reduction search).
