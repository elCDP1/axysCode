# axysCode

TUI file explorer and programmer-oriented text editor in Rust with a `tree`-style file browser on the left and a
lightweight text editor on the right, in a Hyprland-like layout (two
independent panels with a gap between them, not a single shared box).

## Build / run

```
cargo run
```

Opens in the current directory. `cargo run -- /path/to/folder` opens a
folder, while `cargo run -- /path/to/file.txt` opens that file in the editor.

On CachyOS or Arch Linux, install the release package with `pacman -U`:

```bash
sudo pacman -U axyscode-1.1.1-1-x86_64.pkg.tar.zst
```

## Architecture

- `main.rs` — terminal setup/teardown (raw mode, alternate screen).
- `app.rs` — global state (`App`), and enums that control the flow:
  - `Focus`: which panel has focus (`Tree` | `Editor`).
  - `AppMode`: normal, búsqueda, ayuda, prompts, información y confirmaciones.
  - `PendingAction`: an action postponed because it would discard unsaved
    changes (`Quit` | `CloseEditor` | `OpenFile(path)`). The Y/N/C dialog
    is generic and works for all three.
- `tree.rs` — `FileTree`: flat list of visible nodes with lazy expansion,
  directory navigation, filtering and sorting.
- `fs_ops.rs` — filesystem operations, including recursive copy that keeps
  symbolic links as links and refuses existing copy/move destinations.
- `editor.rs` — `Editor` owns one active `Buffer`; it tracks the path, dirty
  state, line ending and `tui-textarea` editing state.
- `input.rs` — all key handling, dispatched by `AppMode` and `Focus`.
  Recoverable I/O errors (permission denied, save failure...) are shown in
  `status_msg` and never propagate to kill the app.
- `ui.rs` — rendering with `ratatui`. A branded header, file browser and
  editor use rounded panels; the editor has a visible action bar at the
  bottom, with advanced actions in `?`.

## Keymap

**Tree** (focus on the left panel)
| Key | Action |
|---|---|
| `↑ ↓` | Move cursor |
| `Enter` | Open file or expand/collapse directory |
| `→` / `←` / `Backspace` | Enter folder / collapse or go to parent |
| `Home` / `End` / `PageUp` / `PageDown` | Move around the list |
| `h` | Toggle hidden files |
| `/` | Filter names in the current directory; blank clears |
| `s` / `R` | Cycle sort by name/size/date; refresh directory |
| `a` / `Shift+A` | Create file / directory |
| `r` / `c` / `m` / `d` | Rename / copy / move / delete (delete confirms) |
| `f` | Search matching names recursively under the current directory |
| `i` | Show type, size, permissions, modification time and directory entry count |
| `?` | Show help with all keybindings |
| Double click | Open selected file or expand a directory |
| `F6` / `Ctrl+Tab` | Toggle focus between browser and editor |
| `q` / `Esc` | Quit (with confirmation if there are unsaved changes) |

**Editor** (focus on the right panel)
| Key | Action |
|---|---|
| `↑ ↓ ← →` | Move cursor |
| `Shift+arrows` | Selection |
| Mouse click and drag | Place cursor, select text and drag a selection to move it |
| `Home / End` | Line start / end |
| `Ctrl+A` | Select all |
| `Ctrl+← / →` | Move by word |
| `Ctrl+Backspace / Delete` | Delete word before / after cursor |
| `Ctrl+C` | Copy |
| `Ctrl+X` | Cut |
| `Ctrl+V` | Paste |
| `Ctrl+Z` | Undo |
| `Ctrl+Y` | Redo |
| `Ctrl+S` | Save |
| `Ctrl+F` | Search (Enter = next match, Esc = close search) |
| `F4` / `Ctrl+H` | Replace all literal text (two prompts) |
| `Ctrl+W` | Close the document (asks if it has unsaved changes) |
| `F6` / `Ctrl+Tab` | Toggle focus between editor and browser |
| `Esc` | Quit (with confirmation if there are unsaved changes) |

Note: only one document is open at a time. Opening another while the current
document has unsaved changes offers save, discard or cancel. `Esc` quits the
program after the same unsaved-changes check.

## Design decisions to remember

- **The editor keeps one document open.** Replacing a dirty document asks
  whether to save, discard or cancel before opening the next one.
- **The editor clipboard is internal.** Copy and cut can be pasted elsewhere
  inside axysCode; connecting to desktop clipboards is future work.
- **`input_without_shortcuts` does not move the cursor.** It only covers
  text input, tab, backspace, delete and enter. Movement (arrows,
  Home/End, selection with Shift) is implemented by hand in `input.rs`
  with `move_cursor` + `start_selection`/`cancel_selection`, to avoid
  inheriting the Emacs-style bindings that `TextArea::input()` applies by
  default.
- **Never use `unwrap_or_default()` when reading a file for editing.** If
  the read fails, the error must be propagated — treating an unreadable
  file as "empty" and then saving it would overwrite the real file with
  nothing.
- **`tui-textarea` needs the `search` feature explicitly.** Without it,
  `set_search_pattern`, `search_forward` and `set_search_style` don't exist
  (they are behind `#[cfg(feature = "search")]`, which enables the optional
  `regex` dependency). `Cargo.toml` already includes it (`features =
  ["crossterm", "search"]`) — if the `Cargo.toml` is ever recreated by hand,
  don't forget this flag or search will fail to compile with "method not
  found" errors.
- **`main.rs` uses a `TerminalGuard` with `Drop`.** Any `?` that aborts
  startup (reading the root directory, creating the `Terminal`...) still
  restores the user's terminal (raw mode, alternate screen, visible cursor)
  because the `Drop` always runs, no matter what. If more startup logic is
  added in the future there is no need to remember to "clean up at the end"
  — it is already covered.
- **The focused panel is distinguished twice:** the border changes color
  (`Cyan` vs `DarkGray`) and, in the tree, the selected row is dimmed to
  grey when that panel doesn't have focus — like an inactive window in a
  tiling manager.
- **File safety:** the editor refuses binary files, invalid UTF-8 and files
  larger than 2 MiB. Saving writes and syncs a temporary file beside the
  destination, then renames it into place; existing LF/CRLF style and the
  final newline are retained and can be edited. A file opened through a
  symlink is saved to its resolved target.
- **Directory links:** symbolic links are shown with `↗` and are not expanded
  as directories, avoiding navigation loops through link cycles. Directory
  listing errors are reported instead of silently dropping entries.

## Remaining work

- Binary preview, very large-file editing, syntax highlighting and persistent
  configuration are not included yet. Arch/CachyOS packaging is provided.
- The information panel calculates directory size on demand, with a limit of
  50,000 entries. Sorting uses the filesystem metadata size for each entry.
- Find and replace is literal text, not regular-expression replacement.

## Build history

First compiled and run successfully with `rustc 1.98.1` (via `rustup` on
Arch Linux/WSL2) in 2026-09. It was debugged by reading real dependency
source in a sandbox with `rustc` 1.75 (which couldn't compile `ratatui`
0.28+ due to the `darling`/`instability` chain requiring 1.88+), so until
that first real compilation a failure went undetected: `tui-textarea` hides
all search functionality (`set_search_pattern`, `search_forward`,
`set_search_style`) behind the optional `search` feature (which enables the
optional `regex` dependency) that was missing from the original `Cargo.toml`.
Fixed — see the corresponding note above.
