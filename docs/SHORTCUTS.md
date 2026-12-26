# QUAZAR — Keyboard & Mouse Shortcuts

QUAZAR has no permanent sidebars or dashboards. Everything is reached through the black hole, the stars and the floating windows that appear on demand.

## Exploring space

| Input | Action |
|---|---|
| Left-drag on empty space | Orbit camera around the current focus |
| Mouse wheel | Zoom in / out (logarithmic, 1.5 – 4000 units) |
| Middle-drag or Shift + left-drag | Pan the focus in the camera plane |
| `W` `A` `S` `D` | Move the focus horizontally relative to the camera |
| `Q` / `E` | Move the focus down / up |
| `Shift` (hold) | Move 3× faster |
| `Space` | Brake camera momentum |
| `Home` | Fly back to the home view of the black hole |
| Left-click a star | Fly to the star and open its document |
| Hover a star | Show title, type and preview |
| Left-click the black hole | Open the radial menu |
| `Esc` | Close the topmost overlay/window, or cancel search/menu; from the free scene, close an open document |
| `F11` | Toggle fullscreen / windowed mode |

## Radial menu (around the black hole)

Inner ring — create: `New Note`, `New Journal`, `New Plan`, `New Task`, `New Event`.

Outer ring — open: `Calendar`, `Search`, `Missions`, `Projects`, `Universes`, `Settings`.

Click outside the menu or press `Esc` to close it.

## Document editor

| Input | Action |
|---|---|
| Typing in the body | Edit Markdown source; autosaves ~0.5 s after the last change |
| `Ctrl+E` | Toggle between Markdown source and rendered preview |
| `Ctrl+S` | Save immediately |
| `Esc` or the close button | Close the document, save pending changes and fly the camera back |
| Click a `[[Wikilink]]` in preview | Open the linked document (or create it if it does not exist) |
| Click a checkbox in preview | Toggle the task item in Markdown |

## Search

| Input | Action |
|---|---|
| Click `Search` in the radial menu (or `Ctrl+F` / `/` when not typing) | Open the search palette |
| Type | Full-text search across the current universe |
| `↑` / `↓` | Move through results |
| `Enter` | Fly the camera to the selected star and highlight it |
| `Enter` again or click `Open` | Open the selected document |
| `Esc` | Close search |

## Calendar & Temporal Space

| Input | Action |
|---|---|
| Click `Calendar` in the radial menu | Open calendar; Temporal Space becomes visible for the first time |
| Arrows / month buttons | Navigate months; the temporal window follows the anchor date |
| `Today` | Reset temporal anchor to today |
| Click a date | Fly to that date's star (when Temporal Space is visible) and open the Day window |

## Lock & security

| Input | Action |
|---|---|
| `Ctrl+L` | Lock the interface if a password is set |
| Any input | Resets the idle-lock timer |
| `Enter` on lock screen | Submit password |

## Diagnostics

| Input | Action |
|---|---|
| `F3` | Toggle diagnostics overlay (FPS, frame time, render scale, GPU backend, object counts) |
| `F1` | Toggle a compact shortcut help overlay |
