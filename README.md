# RustStart

Ultra-low-footprint Windows Start menu and instant app launcher written in pure Rust.

- **0 ms idle CPU** (100% event-driven `GetMessageW`, zero background timers, zero polling loops)
- **Zero Explorer DLL injection and zero keyboard hooks** (`RegisterHotKey` only, no `WH_KEYBOARD_LL`)
- **Indexes Start Menu shortcuts, Rust Tools, Windows Store / UWP / Edge PWA apps, and system/power actions**
- **Fuzzy + prefix + acronym search** with automatic frecency learning and `Ctrl+P` pinning
- **Native Windows 11 look** (PerMonitorV2 DPI, rounded DWM corners, automatic light/dark theme, extracted Windows app icons)

## Shortcuts

- `Alt+Space` (fallback `Ctrl+Shift+Space`) — toggle RustStart open/closed
- Pin `ruststart.exe` to your Windows taskbar — clicking it toggles the Start menu cleanly via single-instance wake
- `Up` / `Down` / `Enter` — navigate and launch
- `Ctrl+P` or right-click — pin or unpin an app to the top
- `Tab` — toggle between `Home` (Pinned + Frequent) and `All Apps`
- `F5` — refresh installed app index
- `Esc` — close
