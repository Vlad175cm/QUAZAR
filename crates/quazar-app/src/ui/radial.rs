//! Radial menu around the black hole: 8 octagonal pixel buttons plus the
//! `New Note` creation submenu (8 document types in 2 columns × 4 rows).

use macroquad::prelude::*;
use quazar_core::DocType;

use crate::gfx::{
    with_alpha, BtnStyle, FontKind, Ui, C_BORDER_DARK, C_GOLD_BRIGHT, C_INSET, C_PURPLE, H, W,
};

/// Horizontal / vertical radius of the button ring around the anchor.
pub const RADIAL_RX: f32 = 122.0;
pub const RADIAL_RY: f32 = 88.0;
/// Size of each octagonal button.
pub const RADIAL_BTN_W: f32 = 86.0;
pub const RADIAL_BTN_H: f32 = 56.0;

/// What a radial button does when clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadialAction {
    /// `New Note` opens (or closes) the creation submenu.
    ToggleNewMenu,
    /// A document type was chosen in the creation submenu.
    Create(DocType),
    Calendar,
    Tasks,
    Search,
    Universes,
    Missions,
    Projects,
    Settings,
}

/// Static description of one radial button.
pub struct RadialItem {
    pub lines: [&'static str; 2],
    pub line_count: usize,
    pub icon: &'static str,
    pub full_name: &'static str,
    pub hint: &'static str,
    pub action: RadialAction,
}

/// The 8 radial buttons, clockwise starting at the top.
pub const RADIAL_ITEMS: [RadialItem; 8] = [
    RadialItem {
        lines: ["New", "Note"],
        line_count: 2,
        icon: "note",
        full_name: "New Note",
        hint: "Create a note, task, event...",
        action: RadialAction::ToggleNewMenu,
    },
    RadialItem {
        lines: ["Calendar", ""],
        line_count: 1,
        icon: "calendar",
        full_name: "Calendar",
        hint: "Month grid & Temporal Space",
        action: RadialAction::Calendar,
    },
    RadialItem {
        lines: ["Tasks", ""],
        line_count: 1,
        icon: "tasks",
        full_name: "Tasks",
        hint: "Open tasks by deadline",
        action: RadialAction::Tasks,
    },
    RadialItem {
        lines: ["Search", ""],
        line_count: 1,
        icon: "search",
        full_name: "Search",
        hint: "Find any document",
        action: RadialAction::Search,
    },
    RadialItem {
        lines: ["Universes", ""],
        line_count: 1,
        icon: "universes",
        full_name: "Universes",
        hint: "Switch, create, demo, backup",
        action: RadialAction::Universes,
    },
    RadialItem {
        lines: ["Missions", ""],
        line_count: 1,
        icon: "missions",
        full_name: "Missions",
        hint: "Track staged missions",
        action: RadialAction::Missions,
    },
    RadialItem {
        lines: ["Projects", ""],
        line_count: 1,
        icon: "projects",
        full_name: "Projects",
        hint: "Planetary systems",
        action: RadialAction::Projects,
    },
    RadialItem {
        lines: ["Settings", ""],
        line_count: 1,
        icon: "settings",
        full_name: "Settings",
        hint: "Audio, security, data...",
        action: RadialAction::Settings,
    },
];

/// Creation submenu entries (2 columns × 4 rows).
pub const CREATE_ITEMS: [(DocType, &str, &str); 8] = [
    (DocType::Note, "Note", "note"),
    (DocType::Journal, "Journal", "journal"),
    (DocType::Plan, "Plan", "plan"),
    (DocType::Task, "Task", "task"),
    (DocType::Event, "Event", "event"),
    (DocType::Diary, "Diary", "diary"),
    (DocType::Knowledge, "Knowledge", "knowledge"),
    (DocType::List, "List", "list"),
];

/// Runtime animation state of the radial menu.
#[derive(Clone, Debug)]
pub struct RadialState {
    pub open: bool,
    pub new_menu: bool,
    pub open_t: f32,
    pub press_anim: [f32; 8],
    pub hover: Option<usize>,
    pub last_hover: Option<usize>,
}

impl Default for RadialState {
    fn default() -> Self {
        RadialState {
            open: false,
            new_menu: false,
            open_t: 0.0,
            press_anim: [0.0; 8],
            hover: None,
            last_hover: None,
        }
    }
}

impl RadialState {
    pub fn open(&mut self) {
        self.open = true;
        self.new_menu = false;
        self.open_t = 0.0;
        self.hover = None;
        self.last_hover = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.new_menu = false;
        self.hover = None;
        self.last_hover = None;
    }

    /// Advance animations. Returns true when the hovered item changed.
    pub fn update(&mut self, dt: f32) -> bool {
        self.open_t = (self.open_t + dt / 0.12).min(1.0);
        for a in &mut self.press_anim {
            *a = (*a - dt).max(0.0);
        }
        self.last_hover != self.hover
    }
}

/// Clamp the menu anchor so the whole ring stays inside the 720×450 canvas.
pub fn radial_anchor(bh_screen: Vec2) -> Vec2 {
    Vec2::new(
        bh_screen.x.clamp(170.0, 550.0),
        bh_screen.y.clamp(120.0, 330.0),
    )
}

/// Button rectangle for item `i` (clockwise from the top).
pub fn radial_button_rect(anchor: Vec2, i: usize) -> Rect {
    let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::FRAC_PI_4;
    let cx = anchor.x + angle.cos() * RADIAL_RX;
    let cy = anchor.y + angle.sin() * RADIAL_RY;
    Rect::new(
        (cx - RADIAL_BTN_W * 0.5).round(),
        (cy - RADIAL_BTN_H * 0.5).round(),
        RADIAL_BTN_W,
        RADIAL_BTN_H,
    )
}

/// Which radial button (if any) contains `point`.
pub fn radial_hit(anchor: Vec2, point: Vec2) -> Option<usize> {
    (0..RADIAL_ITEMS.len()).find(|i| radial_button_rect(anchor, *i).contains(point))
}

/// Rectangle of the `New Note` creation submenu.
pub fn new_menu_rect(anchor: Vec2) -> Rect {
    let w = 212.0;
    let h = 142.0;
    let x = (anchor.x - w * 0.5).clamp(4.0, W - 4.0 - w);
    let below = anchor.y + 62.0;
    let y = if below + h <= H - 4.0 {
        below
    } else {
        (anchor.y - 64.0 - h).max(4.0)
    };
    Rect::new(x.round(), y.round(), w, h)
}

/// Rectangle of creation item `i` inside the submenu.
pub fn new_menu_item_rect(menu: Rect, i: usize) -> Rect {
    let col = (i % 2) as f32;
    let row = (i / 2) as f32;
    Rect::new(
        menu.x + 8.0 + col * 98.0,
        menu.y + 25.0 + row * 27.0,
        96.0,
        23.0,
    )
}

/// Draw the radial menu and submenu. Returns an action when a button was
/// pressed. Clicking outside closes the submenu first, then the radial menu.
pub fn draw_radial(ui: &mut Ui, state: &mut RadialState, bh_screen: Vec2) -> Option<RadialAction> {
    if !state.open {
        return None;
    }
    let anchor = radial_anchor(bh_screen);

    // Dim the scene slightly behind the menu.
    draw_rectangle(0.0, 0.0, W, H, Color::new(0.02, 0.015, 0.06, 0.34));

    let submenu_open = state.new_menu;
    let mut action: Option<RadialAction> = None;
    let mut hovered_idx = None;
    let grow = (state.open_t - 1.0) * 6.0;
    for (i, item) in RADIAL_ITEMS.iter().enumerate() {
        let mut rect = radial_button_rect(anchor, i);
        let is_hover = !submenu_open && rect.contains(ui.input.mouse) && !ui.click_consumed;
        if is_hover {
            hovered_idx = Some(i);
            rect = Rect::new(rect.x - 1.0, rect.y - 1.0, rect.w + 2.0, rect.h + 2.0);
        }
        if grow < 0.0 {
            rect = Rect::new(
                rect.x - grow,
                rect.y - grow,
                rect.w + grow * 2.0,
                rect.h + grow * 2.0,
            );
        }
        let lines = &item.lines[..item.line_count];
        // While the creation submenu is open the ring stays visible but inert.
        if ui.oct_button(rect, item.icon, lines, !submenu_open) {
            action = Some(item.action);
            state.press_anim[i] = 0.14;
        }
        if state.press_anim[i] > 0.0 {
            // Expanding ring of gold sparks on selection.
            let k = state.press_anim[i] / 0.14;
            let col = with_alpha(C_GOLD_BRIGHT, k * 0.85);
            let cx = rect.x + rect.w * 0.5;
            let cy = rect.y + rect.h * 0.5;
            for sp in 0..8 {
                let a = sp as f32 * std::f32::consts::TAU / 8.0;
                let d = 32.0 + (1.0 - k) * 12.0;
                draw_rectangle(
                    (cx + a.cos() * d).round(),
                    (cy + a.sin() * d * 0.8).round(),
                    2.0,
                    2.0,
                    col,
                );
            }
        }
    }
    state.hover = hovered_idx;

    // Hover hint pill (full name + purpose) above/below the ring.
    if let Some(i) = hovered_idx {
        let item = &RADIAL_ITEMS[i];
        let line = format!("{}: {}", item.full_name, item.hint);
        let tw = ui.text_width(FontKind::Label, 9, &line) + 14.0;
        let bx = (anchor.x - tw * 0.5).clamp(6.0, W - 6.0 - tw);
        let by = if anchor.y > 240.0 {
            (anchor.y - 132.0).max(6.0)
        } else {
            (anchor.y + 124.0).min(H - 26.0)
        };
        draw_rectangle(bx, by, tw, 17.0, with_alpha(C_BORDER_DARK, 0.92));
        draw_rectangle(
            bx + 1.0,
            by + 1.0,
            tw - 2.0,
            15.0,
            with_alpha(C_INSET, 0.95),
        );
        draw_rectangle(bx, by, tw, 1.0, C_PURPLE);
        ui.text(FontKind::Label, 9, C_GOLD_BRIGHT, bx + 7.0, by + 4.0, &line);
    }

    if action.is_some() {
        return action;
    }

    // --- New Note submenu (on top of the ring) ------------------------------
    if state.new_menu {
        let menu = new_menu_rect(anchor);
        ui.panel(menu);
        draw_rectangle(
            menu.x + 9.0,
            menu.y + 9.0,
            menu.w - 18.0,
            13.0,
            with_alpha(C_INSET, 0.9),
        );
        ui.text(
            FontKind::LabelBold,
            10,
            C_GOLD_BRIGHT,
            menu.x + 12.0,
            menu.y + 10.0,
            "Create new",
        );
        let mut chosen: Option<DocType> = None;
        for (i, (doc_type, label, icon)) in CREATE_ITEMS.iter().enumerate() {
            let r = new_menu_item_rect(menu, i);
            if ui.button(r, label, Some(icon), BtnStyle::Normal, true) {
                chosen = Some(*doc_type);
            }
        }
        if let Some(t) = chosen {
            state.new_menu = false;
            return Some(RadialAction::Create(t));
        }
        // A press outside the submenu closes it (and is consumed).
        if ui.input.left_pressed && !ui.click_consumed && !menu.contains(ui.input.mouse) {
            ui.click_consumed = true;
            ui.click_this_frame = true;
            state.new_menu = false;
        }
        return None;
    }

    // Click outside any button closes the radial menu.
    if ui.input.left_pressed && !ui.click_consumed {
        ui.click_consumed = true;
        ui.click_this_frame = true;
        state.close();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radial_buttons_fit_the_canvas_for_any_anchor() {
        for bh in [
            Vec2::new(360.0, 225.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(720.0, 450.0),
            Vec2::new(-100.0, 500.0),
            Vec2::new(360.0, -80.0),
        ] {
            let anchor = radial_anchor(bh);
            for i in 0..8 {
                let r = radial_button_rect(anchor, i);
                assert!(r.x >= 0.0 && r.y >= 0.0, "button {i} at {r:?} outside");
                assert!(
                    r.x + r.w <= W && r.y + r.h <= H,
                    "button {i} at {r:?} outside"
                );
            }
            let menu = new_menu_rect(anchor);
            assert!(menu.x >= 0.0 && menu.y >= 0.0 && menu.x + menu.w <= W && menu.y + menu.h <= H);
            for i in 0..8 {
                let r = new_menu_item_rect(menu, i);
                assert!(
                    r.x >= menu.x
                        && r.y >= menu.y
                        && r.x + r.w <= menu.x + menu.w
                        && r.y + r.h <= menu.y + menu.h
                );
            }
        }
    }

    #[test]
    fn radial_order_matches_the_concept_clockwise_from_top() {
        let names: Vec<&str> = RADIAL_ITEMS.iter().map(|i| i.full_name).collect();
        assert_eq!(
            names,
            vec![
                "New Note",
                "Calendar",
                "Tasks",
                "Search",
                "Universes",
                "Missions",
                "Projects",
                "Settings"
            ]
        );
        let anchor = radial_anchor(Vec2::new(360.0, 225.0));
        // Top button is above the anchor, right button to the right, etc.
        let top = radial_button_rect(anchor, 0);
        let right = radial_button_rect(anchor, 2);
        let bottom = radial_button_rect(anchor, 4);
        let left = radial_button_rect(anchor, 6);
        assert!(top.y + top.h < anchor.y);
        assert!((top.x + top.w * 0.5 - anchor.x).abs() <= 1.0);
        assert!(right.x > anchor.x && bottom.y > anchor.y && left.x + left.w < anchor.x);
        // Buttons do not overlap each other.
        for i in 0..8 {
            for j in (i + 1)..8 {
                let a = radial_button_rect(anchor, i);
                let b = radial_button_rect(anchor, j);
                let overlap =
                    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
                assert!(!overlap, "buttons {i} and {j} overlap");
            }
        }
    }

    #[test]
    fn radial_hit_testing_matches_button_rects() {
        let anchor = radial_anchor(Vec2::new(360.0, 225.0));
        for i in 0..8 {
            let r = radial_button_rect(anchor, i);
            let center = Vec2::new(r.x + r.w * 0.5, r.y + r.h * 0.5);
            assert_eq!(radial_hit(anchor, center), Some(i));
            assert_eq!(radial_hit(anchor, Vec2::new(r.x + 1.0, r.y + 1.0)), Some(i));
        }
        // The black hole centre is not a button.
        assert_eq!(radial_hit(anchor, anchor), None);
        assert_eq!(radial_hit(anchor, Vec2::new(5.0, 5.0)), None);
    }

    #[test]
    fn create_items_cover_eight_types() {
        let names: Vec<&str> = CREATE_ITEMS.iter().map(|(_, l, _)| *l).collect();
        assert_eq!(
            names,
            vec![
                "Note",
                "Journal",
                "Plan",
                "Task",
                "Event",
                "Diary",
                "Knowledge",
                "List"
            ]
        );
        let types: std::collections::HashSet<DocType> =
            CREATE_ITEMS.iter().map(|(t, _, _)| *t).collect();
        assert_eq!(types.len(), 8);
    }
}
