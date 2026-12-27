# QUAZAR Pixel Edition — Controls

QUAZAR has no permanent sidebars or dashboards. The pixel black hole at the centre is the control centre; everything else appears on demand. The same reference is available in-app with `Ctrl+H` or `F1` (Hotkeys panel), and `Alt+H` hides or shows the HUD.

## Exploring space

| Input | Action |
|---|---|
| Click the singularity (black hole) | Open the 8-button radial menu around it |
| `W` `A` `S` `D` or arrow keys | Move the camera (hold `Shift` to go faster) |
| Drag on empty space | Pan the camera; a click without drag selects instead |
| Mouse wheel | Zoom in / out in quantized pixel steps, anchored at the cursor |
| `Home` | Fly back to the black-hole home view |
| Hover a star, planet or comet | Pixel tooltip with title, type and preview |
| Click a star / planet / comet | Fly to it and open its editor |
| Click outside a menu / `Esc` | Close the menu or topmost layer |

## Radial menu (around the black hole)

8 octagonal buttons, clockwise from the top:

| Button | Action |
|---|---|
| **New Note** | Open the creation submenu: Note, Journal, Plan, Task, Event, Diary, Knowledge, List |
| **Calendar** | Month grid, upcoming events and Temporal Space (reveals it on first open) |
| **Tasks** | Open tasks grouped Overdue / Today / Upcoming / No date; quick add and complete |
| **Search** | Full-text search palette (`Ctrl+F` or `/` when idle) |
| **Universes** | Switch, create, create demo universe, backup current |
| **Missions** | Mission list with progress and New Mission |
| **Projects** | Planetary systems: project planets, progress, New Project |
| **Settings** | General, Audio, Security, Data, Constellations, About |

`Esc` closes the New Note submenu first, then the radial menu. Clicking outside the menu closes it.

## Editor (floating pixel window)

| Input | Action |
|---|---|
| New document opened | Title field is focused with its full default title selected — the first typed character replaces “Untitled …” |
| Typing in title / body | Autosaves 0.5 s after the last change |
| Title cleared while typing | The field stays empty while you type (autosave stores the default title in the vault but never overwrites your field); leaving the field or closing with it empty restores the default title |
| `Ctrl+A` in a focused field | Select all text (typing, Backspace or Delete replaces the selection; `Shift` + arrows/Home/End extends it) |
| `Ctrl+E` or Source/Preview button | Toggle Markdown source ↔ rendered preview |
| `Ctrl+S` | Save immediately |
| Click a checkbox in preview | Toggle that task item in the Markdown source |
| Click a `[[Wikilink]]` in preview | Open the linked document, or create it |
| Add subtask button | Append `- [ ] ` to a task body |
| `Esc` or window close × | Flush changes, close and fly the camera back |
| Details tab | Type, tags, project, constellation, attachments, backlinks and type-specific fields |

If saving fails, the window stays open with the draft intact and closing is blocked until the save succeeds.

## Search

| Input | Action |
|---|---|
| `Ctrl+F` or `/` (when not typing) | Open the search palette |
| Type | Live FTS results; empty query lists recent documents |
| `↑` / `↓` or mouse wheel | Move through results |
| `Enter` or click a row | Fly the camera to the star, highlight it and its links |
| `Enter` again or `Open` | Open the editor for the selection |
| `Esc` | Close the palette without flying |

## Calendar & Day

| Input | Action |
|---|---|
| Arrow / month buttons | Navigate months; `Today` returns to the current month |
| Click a date | Re-anchor Temporal Space if needed, open the Day window and fly to the date star |
| `←` / `→` in Day | Previous / next day when no text field is focused |
| `+ Event` in Day | Create an event for that date (09:00–10:00) and open it |
| Add task for this day | Create a task scheduled for that date |
| Journal / Plan text boxes | Lazy daily documents, saved automatically; `Journal` / `Plan` buttons open the full editor |

## Lock & security

| Input | Action |
|---|---|
| `Ctrl+L` | Lock the interface (does nothing until a password is set in Settings → Security) |
| Idle timeout | Settings → Security: Off / 5 / 15 / 30 / 60 minutes |
| `Enter` / `Tab` | Submit password / move focus between password, Unlock and Quit |
| `Esc` | Ignored while locked (no bypass) |

The password locks the interface only; vault files remain plain Markdown on disk.

## HUD, hotkeys, diagnostics & shell

| Input | Action |
|---|---|
| `Alt+H` | Hide / show the whole HUD (logo, title, subtitle, clock/date, key hints, planet emblem). Windows, menus, tooltips, toasts and F3 diagnostics stay visible; the state is not persisted |
| `Ctrl+H` or `F1` | Toggle the Hotkeys (controls reference) panel — both keys are aliases and work from anywhere except the lock screen |
| `F3` | Diagnostics overlay (FPS, frame time, logical scale, docs, audio, camera) |
| `F11` | Toggle fullscreen / windowed |
| `Esc` | Close the topmost layer, or clear the search selection and fly back |
| Window close / window-manager close shortcut (`Mod+Q`) | Save state and exit cleanly; the single-instance lock is released |
| `--fullscreen` / `--windowed` | Start fullscreen or in the default 1440×900 window |
