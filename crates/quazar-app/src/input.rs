//! Logical input: window→logical mouse mapping, a per-frame input snapshot
//! and a small text-edit model shared by every text field in the app.

use macroquad::input::{
    get_char_pressed, get_keys_pressed, is_key_down, is_mouse_button_down, is_mouse_button_pressed,
    is_mouse_button_released, mouse_position, mouse_wheel, KeyCode, MouseButton,
};
use macroquad::prelude::Vec2;

use crate::camera::{VIEW_H, VIEW_W};

/// Maps physical window coordinates to the logical 720×450 canvas.
///
/// The logical canvas is blitted with the largest integer scale that fits the
/// window (at least 1) and centered, leaving letterbox bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportMap {
    pub win_w: f32,
    pub win_h: f32,
    pub scale: f32,
    pub offset: Vec2,
}

impl ViewportMap {
    pub fn from_window(win_w: f32, win_h: f32) -> Self {
        let win_w = if win_w.is_finite() {
            win_w.max(1.0)
        } else {
            VIEW_W
        };
        let win_h = if win_h.is_finite() {
            win_h.max(1.0)
        } else {
            VIEW_H
        };
        let raw = (win_w / VIEW_W).min(win_h / VIEW_H);
        // Integer scale of at least 1 (fractional only when the window is
        // smaller than the logical canvas, so content is never cropped).
        let scale = if raw >= 1.0 { raw.floor() } else { raw };
        let offset = Vec2::new(
            ((win_w - VIEW_W * scale) * 0.5).round(),
            ((win_h - VIEW_H * scale) * 0.5).round(),
        );
        ViewportMap {
            win_w,
            win_h,
            scale,
            offset,
        }
    }

    /// Physical window pixel → logical canvas coordinate.
    pub fn to_logical(&self, win: Vec2) -> Vec2 {
        (win - self.offset) / self.scale
    }

    /// Logical canvas coordinate → physical window pixel.
    pub fn to_window(&self, logical: Vec2) -> Vec2 {
        logical * self.scale + self.offset
    }

    /// Destination rectangle of the logical canvas in window pixels.
    pub fn dest_rect(&self) -> (f32, f32, f32, f32) {
        (
            self.offset.x,
            self.offset.y,
            VIEW_W * self.scale,
            VIEW_H * self.scale,
        )
    }

    pub fn in_window(&self, logical: Vec2) -> bool {
        logical.x >= 0.0 && logical.y >= 0.0 && logical.x <= VIEW_W && logical.y <= VIEW_H
    }
}

/// Snapshot of all input relevant for one frame (logical coordinates).
#[derive(Clone, Debug, Default)]
pub struct InputFrame {
    /// Mouse position in physical window pixels.
    pub mouse_win: Vec2,
    /// Mouse position in logical canvas coordinates.
    pub mouse: Vec2,
    pub left_pressed: bool,
    pub left_released: bool,
    pub left_down: bool,
    pub right_pressed: bool,
    /// Raw wheel delta (positive = scroll up / wheel away from the user).
    pub wheel: f32,
    pub keys_pressed: Vec<KeyCode>,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub chars: Vec<char>,
}

impl InputFrame {
    /// Capture the frame from macroquad. Must be called once per frame before
    /// any `get_char_pressed()` consumer.
    pub fn capture(map: &ViewportMap) -> Self {
        let (mx, my) = mouse_position();
        let mouse_win = Vec2::new(mx, my);
        let mut keys_pressed: Vec<KeyCode> = get_keys_pressed().into_iter().collect();
        keys_pressed.sort_by_key(|k| format!("{k:?}"));
        let mut chars = Vec::new();
        while let Some(c) = get_char_pressed() {
            chars.push(c);
        }
        let (_, wy) = mouse_wheel();
        let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let alt = is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt);
        InputFrame {
            mouse_win,
            mouse: map.to_logical(mouse_win),
            left_pressed: is_mouse_button_pressed(MouseButton::Left),
            left_released: is_mouse_button_released(MouseButton::Left),
            left_down: is_mouse_button_down(MouseButton::Left),
            right_pressed: is_mouse_button_pressed(MouseButton::Right),
            wheel: wy,
            keys_pressed,
            ctrl,
            shift,
            alt,
            chars,
        }
    }

    pub fn key_pressed(&self, key: KeyCode) -> bool {
        self.keys_pressed.contains(&key)
    }

    pub fn key_any(&self, keys: &[KeyCode]) -> bool {
        keys.iter().any(|k| self.keys_pressed.contains(k))
    }

    /// True when the frame contains any user activity (resets idle timer).
    pub fn any_activity(&self) -> bool {
        self.left_pressed
            || self.right_pressed
            || self.left_down
            || self.wheel != 0.0
            || !self.keys_pressed.is_empty()
            || !self.chars.is_empty()
    }

    /// Test helper: a frame with only the mouse placed somewhere.
    pub fn at(mouse: Vec2) -> Self {
        InputFrame {
            mouse_win: mouse * 2.0,
            mouse,
            ..Default::default()
        }
    }

    /// Test helper: a left click (press) at a logical position.
    pub fn click(mouse: Vec2) -> Self {
        InputFrame {
            mouse_win: mouse * 2.0,
            mouse,
            left_pressed: true,
            left_down: true,
            left_released: true,
            ..Default::default()
        }
    }

    /// Test helper: typed characters and keys.
    pub fn typed(chars: &str, keys: &[KeyCode]) -> Self {
        InputFrame {
            keys_pressed: keys.to_vec(),
            chars: chars.chars().collect(),
            ..Default::default()
        }
    }
}

/// Result of feeding one frame to a text edit widget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditResult {
    pub changed: bool,
    pub submitted: bool,
}

/// State of a single-line or multiline text field.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextEdit {
    pub text: String,
    /// Caret position as a byte index on a UTF-8 char boundary.
    pub cursor: usize,
    /// Seconds since the caret last moved (drives blinking).
    pub blink: f32,
    /// Pixel scroll offset kept by the renderer (vertical for multiline,
    /// horizontal for single-line).
    pub scroll: f32,
    pub multiline: bool,
    pub mask: bool,
}

impl TextEdit {
    pub fn single() -> Self {
        TextEdit::default()
    }

    pub fn multi() -> Self {
        TextEdit {
            multiline: true,
            ..Default::default()
        }
    }

    pub fn masked() -> Self {
        TextEdit {
            mask: true,
            ..Default::default()
        }
    }

    pub fn with_text(mut self, s: &str) -> Self {
        self.set_text(s);
        self
    }

    /// Replace the contents and move the caret to the end.
    pub fn set_text(&mut self, s: &str) {
        self.text.clear();
        if self.multiline {
            self.text
                .push_str(s.replace("\r\n", "\n").replace('\r', "\n").as_str());
        } else {
            self.text.push_str(&s.replace(['\n', '\r'], " "));
        }
        self.cursor = self.text.len();
        self.scroll = 0.0;
        self.blink = 0.0;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.scroll = 0.0;
        self.blink = 0.0;
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn prev_boundary(&self, idx: usize) -> usize {
        let mut i = idx.min(self.text.len());
        if i == 0 {
            return 0;
        }
        i -= 1;
        while i > 0 && !self.text.is_char_boundary(i) {
            i -= 1;
        }
        i
    }

    fn next_boundary(&self, idx: usize) -> usize {
        let mut i = idx.min(self.text.len());
        if i >= self.text.len() {
            return self.text.len();
        }
        i += 1;
        while i < self.text.len() && !self.text.is_char_boundary(i) {
            i += 1;
        }
        i
    }

    fn anchor(&mut self) {
        if self.cursor > self.text.len() || !self.text.is_char_boundary(self.cursor) {
            self.cursor = self.text.len();
        }
    }

    fn touch(&mut self) -> bool {
        self.anchor();
        self.blink = 0.0;
        true
    }

    /// Insert one character at the caret. Returns true when changed.
    pub fn insert_char(&mut self, ch: char) -> bool {
        if ch == '\r' {
            return false;
        }
        if ch == '\n' {
            if !self.multiline {
                return false;
            }
        } else if ch.is_control() {
            return false;
        }
        self.anchor();
        self.text.insert(self.cursor, ch);
        self.cursor += ch.len_utf8();
        self.touch()
    }

    /// Insert a string (newlines become spaces in single-line fields).
    pub fn insert_str(&mut self, s: &str) -> bool {
        let mut changed = false;
        for ch in s.chars() {
            changed |= self.insert_char(ch);
        }
        changed
    }

    pub fn backspace(&mut self) -> bool {
        self.anchor();
        if self.cursor == 0 {
            return false;
        }
        let prev = self.prev_boundary(self.cursor);
        self.text.replace_range(prev..self.cursor, "");
        self.cursor = prev;
        self.touch()
    }

    pub fn delete(&mut self) -> bool {
        self.anchor();
        if self.cursor >= self.text.len() {
            return false;
        }
        let next = self.next_boundary(self.cursor);
        self.text.replace_range(self.cursor..next, "");
        self.touch()
    }

    pub fn move_left(&mut self) -> bool {
        self.anchor();
        if self.cursor > 0 {
            self.cursor = self.prev_boundary(self.cursor);
            self.blink = 0.0;
            return true;
        }
        false
    }

    pub fn move_right(&mut self) -> bool {
        self.anchor();
        if self.cursor < self.text.len() {
            self.cursor = self.next_boundary(self.cursor);
            self.blink = 0.0;
            return true;
        }
        false
    }

    fn line_start(&self, pos: usize) -> usize {
        match self.text[..pos].rfind('\n') {
            Some(i) => i + 1,
            None => 0,
        }
    }

    fn line_end(&self, pos: usize) -> usize {
        match self.text[pos..].find('\n') {
            Some(i) => pos + i,
            None => self.text.len(),
        }
    }

    pub fn move_home(&mut self) -> bool {
        self.anchor();
        let target = if self.multiline {
            self.line_start(self.cursor)
        } else {
            0
        };
        let moved = target != self.cursor;
        self.cursor = target;
        self.blink = 0.0;
        moved
    }

    pub fn move_end(&mut self) -> bool {
        self.anchor();
        let target = if self.multiline {
            self.line_end(self.cursor)
        } else {
            self.text.len()
        };
        let moved = target != self.cursor;
        self.cursor = target;
        self.blink = 0.0;
        moved
    }

    fn line_col(&self, pos: usize) -> usize {
        self.text[self.line_start(pos)..pos].chars().count()
    }

    fn byte_at_col(&self, line_start: usize, col: usize) -> usize {
        let line_end = self.line_end(line_start);
        for (count, (n, _)) in self.text[line_start..line_end].char_indices().enumerate() {
            if count == col {
                return line_start + n;
            }
        }
        line_end
    }

    fn move_vertical(&mut self, up: bool) -> bool {
        self.anchor();
        if !self.multiline {
            return false;
        }
        let start = self.line_start(self.cursor);
        let col = self.line_col(self.cursor);
        if up {
            if start == 0 {
                return false;
            }
            let prev_start = self.line_start(start - 1);
            self.cursor = self.byte_at_col(prev_start, col);
        } else {
            let end = self.line_end(self.cursor);
            if end >= self.text.len() {
                return false;
            }
            let next_start = end + 1;
            self.cursor = self.byte_at_col(next_start, col);
        }
        self.blink = 0.0;
        true
    }

    pub fn move_up(&mut self) -> bool {
        self.move_vertical(true)
    }

    pub fn move_down(&mut self) -> bool {
        self.move_vertical(false)
    }

    /// Apply one frame of keyboard input. `ctrl`/`alt` combinations are left
    /// to the application (shortcuts such as Ctrl+S / Ctrl+E).
    pub fn handle(&mut self, input: &InputFrame) -> EditResult {
        let mut res = EditResult::default();
        for key in &input.keys_pressed {
            match key {
                KeyCode::Backspace => res.changed |= self.backspace(),
                KeyCode::Delete => res.changed |= self.delete(),
                KeyCode::Left => {
                    self.move_left();
                }
                KeyCode::Right => {
                    self.move_right();
                }
                KeyCode::Up => {
                    self.move_up();
                }
                KeyCode::Down => {
                    self.move_down();
                }
                KeyCode::Home => {
                    self.move_home();
                }
                KeyCode::End => {
                    self.move_end();
                }
                KeyCode::Enter | KeyCode::KpEnter => {
                    if self.multiline {
                        res.changed |= self.insert_char('\n');
                    } else {
                        res.submitted = true;
                    }
                }
                _ => {}
            }
        }
        if !input.ctrl && !input.alt {
            for &ch in &input.chars {
                res.changed |= self.insert_char(ch);
            }
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_mapping_1440x900_is_exact_double() {
        let m = ViewportMap::from_window(1440.0, 900.0);
        assert_eq!(m.scale, 2.0);
        assert_eq!(m.offset, Vec2::ZERO);
        assert_eq!(
            m.to_logical(Vec2::new(100.0, 200.0)),
            Vec2::new(50.0, 100.0)
        );
        assert_eq!(
            m.to_logical(Vec2::new(1439.0, 899.0)),
            Vec2::new(719.5, 449.5)
        );
        assert_eq!(
            m.to_window(Vec2::new(360.0, 225.0)),
            Vec2::new(720.0, 450.0)
        );
        assert_eq!(m.dest_rect(), (0.0, 0.0, 1440.0, 900.0));
    }

    #[test]
    fn window_mapping_letterboxes_odd_sizes() {
        // 1280×800 → integer scale 1 centred: offset (280, 175).
        let m = ViewportMap::from_window(1280.0, 800.0);
        assert_eq!(m.scale, 1.0);
        assert_eq!(m.offset, Vec2::new(280.0, 175.0));
        assert_eq!(m.to_logical(Vec2::new(300.0, 200.0)), Vec2::new(20.0, 25.0));
        assert!(!m.in_window(m.to_logical(Vec2::new(10.0, 10.0))));
        assert!(m.in_window(m.to_logical(Vec2::new(600.0, 400.0))));

        // 1600×900 → scale 2, horizontal bars of 80 px.
        let m = ViewportMap::from_window(1600.0, 900.0);
        assert_eq!(m.scale, 2.0);
        assert_eq!(m.offset, Vec2::new(80.0, 0.0));
        assert_eq!(m.to_logical(Vec2::new(80.0, 0.0)), Vec2::new(0.0, 0.0));
        assert_eq!(
            m.to_logical(Vec2::new(1520.0, 900.0)),
            Vec2::new(720.0, 450.0)
        );

        // 1920×1080 → scale 2, bars (240, 90).
        let m = ViewportMap::from_window(1920.0, 1080.0);
        assert_eq!(m.scale, 2.0);
        assert_eq!(m.offset, Vec2::new(240.0, 90.0));

        // 2560×1440 → scale 3, bars (200, 45).
        let m = ViewportMap::from_window(2560.0, 1440.0);
        assert_eq!(m.scale, 3.0);
        assert_eq!(m.offset, Vec2::new(200.0, 45.0));

        // Exact logical size → scale 1.
        let m = ViewportMap::from_window(720.0, 450.0);
        assert_eq!(m.scale, 1.0);
        assert_eq!(m.offset, Vec2::ZERO);
    }

    #[test]
    fn window_mapping_roundtrips_and_never_crashes_on_weird_sizes() {
        for (w, h) in [
            (1440.0, 900.0),
            (1280.0, 800.0),
            (1920.108_f32, 1080.0),
            (640.0, 400.0),
            (1.0, 1.0),
            (0.0, -5.0),
            (f32::NAN, f32::INFINITY),
        ] {
            let m = ViewportMap::from_window(w, h);
            assert!(m.scale > 0.0 && m.scale.is_finite());
            let p = Vec2::new(123.25, 234.5);
            let back = m.to_logical(m.to_window(p));
            assert!((back.x - p.x).abs() < 1e-3 && (back.y - p.y).abs() < 1e-3);
        }
        // Bigger-than-logical-but-not-integer window keeps scale 1.
        let m = ViewportMap::from_window(1000.0, 700.0);
        assert_eq!(m.scale, 1.0);
        // Smaller than logical: fractional downscale, content stays visible.
        let m = ViewportMap::from_window(360.0, 225.0);
        assert!((m.scale - 0.5).abs() < 1e-6);
        assert_eq!(m.dest_rect(), (0.0, 0.0, 360.0, 225.0));
    }

    #[test]
    fn text_input_insert_and_backspace() {
        let mut e = TextEdit::single();
        assert!(e.insert_char('h'));
        assert!(e.insert_char('i'));
        assert!(e.insert_str(" there"));
        assert_eq!(e.text, "hi there");
        assert_eq!(e.cursor, 8);
        assert!(e.backspace());
        assert_eq!(e.text, "hi ther");
        assert!(!e.insert_char('\n'), "single-line rejects newlines");
        assert!(!e.insert_char('\u{7}'), "control chars rejected");
        assert!(e.backspace());
        assert!(e.backspace());
        assert_eq!(e.text, "hi th");
        // Unicode safety.
        e.insert_char('é');
        assert_eq!(e.text, "hi thé");
        assert!(e.backspace());
        assert_eq!(e.text, "hi th");
    }

    #[test]
    fn text_input_delete_and_arrows_home_end() {
        let mut e = TextEdit::single().with_text("abcd");
        assert_eq!(e.cursor, 4);
        e.move_home();
        assert_eq!(e.cursor, 0);
        assert!(e.delete());
        assert_eq!(e.text, "bcd");
        assert_eq!(e.cursor, 0);
        e.move_end();
        assert_eq!(e.cursor, 3);
        e.move_left();
        e.move_left();
        assert_eq!(e.cursor, 1);
        assert!(e.backspace());
        assert_eq!(e.text, "cd");
        assert_eq!(e.cursor, 0);
        assert!(e.move_right());
        assert_eq!(e.cursor, 1);
        assert!(e.move_end());
        assert_eq!(e.cursor, 2);
        assert!(!e.delete());
        assert!(!e.move_right());
        assert!(e.backspace());
        assert_eq!(e.text, "c");
    }

    #[test]
    fn text_input_multiline_navigation() {
        let mut e = TextEdit::multi().with_text("one\ntwo\nthree");
        // Caret starts at the end of "three".
        assert_eq!(e.cursor, e.text.len());
        assert!(e.move_up());
        assert_eq!(e.cursor, 7, "end of 'two'");
        assert!(e.move_home());
        assert_eq!(e.cursor, 4, "start of 'two'");
        assert!(e.move_up());
        assert_eq!(e.cursor, 0);
        assert!(!e.move_up());
        assert!(e.move_down());
        assert_eq!(e.cursor, 4);
        assert!(e.move_end());
        e.insert_char('\n');
        e.insert_str("x");
        assert_eq!(e.text, "one\ntwo\nx\nthree");
        assert!(e.move_up());
        assert_eq!(e.cursor, 5, "keeps column 1 on the previous line");
        assert!(e.move_home());
        assert_eq!(e.cursor, 4);
        assert!(e.backspace(), "backspace at line start joins lines");
        assert_eq!(e.text, "onetwo\nx\nthree");
        assert_eq!(e.cursor, 3);
        assert!(e.move_end());
        assert_eq!(e.cursor, 6);
        assert!(e.delete());
        assert_eq!(e.text, "onetwox\nthree");
    }

    #[test]
    fn text_input_handle_keys_and_chars() {
        let mut e = TextEdit::single().with_text("helo");
        let input = InputFrame::typed("l", &[KeyCode::Left, KeyCode::Left]);
        let r = e.handle(&input);
        assert!(r.changed && !r.submitted);
        assert_eq!(e.text, "hello");
        assert_eq!(e.cursor, 3);

        let enter = InputFrame::typed("", &[KeyCode::Enter]);
        let r = e.handle(&enter);
        assert!(r.submitted && !r.changed);
        assert_eq!(e.text, "hello");

        // Ctrl combinations do not insert characters.
        let mut ctrl = InputFrame::typed("s", &[]);
        ctrl.ctrl = true;
        let r = e.handle(&ctrl);
        assert!(!r.changed);

        // Multiline Enter inserts a newline and does not submit.
        let mut m = TextEdit::multi().with_text("a");
        let r = m.handle(&InputFrame::typed("b", &[KeyCode::Enter]));
        assert!(r.changed && !r.submitted);
        assert_eq!(m.text, "a\nb");
    }

    #[test]
    fn text_input_len_and_weird_frames_do_not_panic() {
        let mut e = TextEdit::multi();
        // Simulate a frame with many keys; nothing should panic.
        let many = InputFrame::typed(
            "åß∂",
            &[
                KeyCode::Backspace,
                KeyCode::Delete,
                KeyCode::Home,
                KeyCode::End,
                KeyCode::Up,
                KeyCode::Down,
                KeyCode::Left,
                KeyCode::Right,
                KeyCode::Enter,
            ],
        );
        e.handle(&many);
        assert_eq!(e.text, "\nåß∂");
        e.cursor = 9999;
        e.backspace();
        assert!(e.text.len() < 20);
        let mut empty = TextEdit::single();
        assert!(!empty.backspace());
        assert!(!empty.delete());
        assert!(!empty.move_left());
        assert!(!empty.move_right());
        assert!(!empty.move_up());
        assert!(!empty.move_down());
        empty.set_text("a\nb\rc");
        assert_eq!(empty.text, "a b c");
    }
}
