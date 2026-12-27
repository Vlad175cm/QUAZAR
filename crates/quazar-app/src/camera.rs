//! 2D camera for the pixel universe: smooth pan/zoom, quantized zoom steps,
//! anchored wheel zoom, smooth flights and parallax helpers.
//!
//! Screen space is the logical 720×450 canvas with y pointing down and the
//! origin in the top-left corner.

use macroquad::prelude::Vec2;

/// Logical canvas width.
pub const VIEW_W: f32 = 720.0;
/// Logical canvas height.
pub const VIEW_H: f32 = 450.0;
/// Screen-space center of the logical canvas.
pub const VIEW_CENTER: Vec2 = Vec2::new(VIEW_W / 2.0, VIEW_H / 2.0);

/// Quantized zoom steps used by the wheel.
pub const ZOOM_STEPS: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
/// Index of the default zoom (1.0).
pub const ZOOM_DEFAULT_INDEX: usize = 2;

/// A camera pose: world point at the view center plus zoom factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPose {
    pub center: Vec2,
    pub zoom: f32,
}

impl CameraPose {
    pub fn home() -> Self {
        CameraPose {
            center: Vec2::ZERO,
            zoom: 1.0,
        }
    }

    pub fn new(center: Vec2, zoom: f32) -> Self {
        CameraPose { center, zoom }
    }

    /// Clamp to the finite world range and the supported zoom interval.
    pub fn clamped(self) -> Self {
        if !self.center.x.is_finite()
            || !self.center.y.is_finite()
            || !self.zoom.is_finite()
            || self.zoom <= 0.0
        {
            return CameraPose::home();
        }
        CameraPose {
            center: Vec2::new(
                self.center.x.clamp(-700.0, 700.0),
                self.center.y.clamp(-520.0, 520.0),
            ),
            zoom: self
                .zoom
                .clamp(ZOOM_STEPS[0], ZOOM_STEPS[ZOOM_STEPS.len() - 1]),
        }
    }

    pub fn to_array(self) -> [f32; 3] {
        [self.center.x, self.center.y, self.zoom]
    }

    pub fn from_array(a: [f32; 3]) -> Option<Self> {
        if a.iter().all(|v| v.is_finite()) && a[2] > 0.0 {
            Some(CameraPose::new(Vec2::new(a[0], a[1]), a[2]).clamped())
        } else {
            None
        }
    }
}

/// Index of the zoom step nearest to `zoom`.
pub fn nearest_zoom_index(zoom: f32) -> usize {
    let mut best = ZOOM_DEFAULT_INDEX;
    let mut best_d = f32::MAX;
    for (i, z) in ZOOM_STEPS.iter().enumerate() {
        let d = (z - zoom).abs();
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    best
}

#[derive(Clone, Copy, Debug)]
struct Flight {
    from: CameraPose,
    to: CameraPose,
    t: f32,
    dur: f32,
}

/// Smooth easing (smoothstep) used by camera flights and UI animations.
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Camera with a current (rendered) pose, a target pose and optional flight.
#[derive(Clone, Debug)]
pub struct Camera {
    pub current: CameraPose,
    pub target: CameraPose,
    pub zoom_index: usize,
    flight: Option<Flight>,
}

impl Default for Camera {
    fn default() -> Self {
        Self::new()
    }
}

impl Camera {
    pub fn new() -> Self {
        Camera {
            current: CameraPose::home(),
            target: CameraPose::home(),
            zoom_index: ZOOM_DEFAULT_INDEX,
            flight: None,
        }
    }

    pub fn is_flying(&self) -> bool {
        self.flight.is_some()
    }

    /// Advance smoothing / flight. Returns true on the frame a flight ends.
    pub fn update(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0.0, 0.1);
        if let Some(mut fl) = self.flight {
            fl.t += dt;
            let k = ease(fl.t / fl.dur.max(0.0001));
            self.current = CameraPose {
                center: fl.from.center.lerp(fl.to.center, k),
                zoom: fl.from.zoom + (fl.to.zoom - fl.from.zoom) * k,
            };
            self.target = self.current;
            if fl.t >= fl.dur {
                self.current = fl.to;
                self.target = fl.to;
                self.flight = None;
                self.zoom_index = nearest_zoom_index(self.target.zoom);
                return true;
            }
            self.flight = Some(fl);
            return false;
        }
        let k = 1.0 - (-dt * 16.0).exp();
        self.current.center = self.current.center.lerp(self.target.center, k);
        self.current.zoom += (self.target.zoom - self.current.zoom) * k;
        if (self.current.zoom - self.target.zoom).abs() < 0.0005 {
            self.current.zoom = self.target.zoom;
        }
        if self.current.center.distance(self.target.center) < 0.02 {
            self.current.center = self.target.center;
        }
        false
    }

    /// Cancel any flight and keep the current (visual) pose as the new target.
    pub fn cancel_flight(&mut self) {
        if self.flight.take().is_some() {
            self.target = self.current;
            self.zoom_index = nearest_zoom_index(self.target.zoom);
        }
    }

    /// Set a new target pose; `instant` snaps immediately.
    pub fn set_pose(&mut self, pose: CameraPose, instant: bool) {
        self.flight = None;
        let pose = pose.clamped();
        self.target = pose;
        self.zoom_index = nearest_zoom_index(pose.zoom);
        if instant {
            self.current = pose;
        }
    }

    /// Smoothly fly to `pose` over `secs` seconds.
    pub fn fly_to(&mut self, pose: CameraPose, secs: f32, reduce_motion: bool) {
        let to = pose.clamped();
        let dur = if reduce_motion { 0.05 } else { secs.max(0.05) };
        self.zoom_index = nearest_zoom_index(to.zoom);
        if reduce_motion {
            self.flight = None;
            self.target = to;
            self.current = to;
            return;
        }
        self.flight = Some(Flight {
            from: self.current,
            to,
            t: 0.0,
            dur,
        });
    }

    /// Pan the target center (cancels flights).
    pub fn pan(&mut self, delta_world: Vec2) {
        self.cancel_flight();
        self.target.center = (self.target.center + delta_world)
            .clamp(Vec2::new(-700.0, -520.0), Vec2::new(700.0, 520.0));
    }

    pub fn screen_to_world(&self, screen: Vec2) -> Vec2 {
        (screen - VIEW_CENTER) / self.current.zoom + self.current.center
    }

    pub fn world_to_screen(&self, world: Vec2) -> Vec2 {
        (world - self.current.center) * self.current.zoom + VIEW_CENTER
    }

    /// Project a world point on a parallax layer (parallax 0 = infinitely far,
    /// 1 = main world layer).
    pub fn layer_to_screen(&self, layer_pos: Vec2, parallax: f32) -> Vec2 {
        (layer_pos - self.current.center * parallax) * self.current.zoom + VIEW_CENTER
    }

    /// Step the zoom by `dir` (+1 in, -1 out) keeping `anchor` (screen point)
    /// fixed over the same world location. Returns true when zoom changed.
    pub fn zoom_step(&mut self, dir: i32, anchor: Vec2) -> bool {
        let cur = nearest_zoom_index(self.target.zoom);
        let next = (cur as i32 + dir).clamp(0, ZOOM_STEPS.len() as i32 - 1) as usize;
        if next == cur {
            return false;
        }
        self.cancel_flight();
        let anchor_world = (anchor - VIEW_CENTER) / self.target.zoom + self.target.center;
        let new_zoom = ZOOM_STEPS[next];
        let new_center = anchor_world - (anchor - VIEW_CENTER) / new_zoom;
        self.zoom_index = next;
        self.target = CameraPose::new(new_center, new_zoom).clamped();
        true
    }

    /// Pose that places `world` at screen position `screen` with `zoom`.
    pub fn pose_looking_at(world: Vec2, screen: Vec2, zoom: f32) -> CameraPose {
        let center = world - (screen - VIEW_CENTER) / zoom;
        CameraPose::new(center, zoom).clamped()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_screen_roundtrip() {
        let mut cam = Camera::new();
        let p = Vec2::new(120.0, -45.0);
        let s = cam.world_to_screen(p);
        assert!((s.x - 480.0).abs() < 1e-4);
        assert!((s.y - 180.0).abs() < 1e-4);
        let back = cam.screen_to_world(s);
        assert!(back.distance(p) < 1e-3);

        cam.set_pose(CameraPose::new(Vec2::new(50.0, 20.0), 1.25), true);
        let s = cam.world_to_screen(p);
        let back = cam.screen_to_world(s);
        assert!(back.distance(p) < 1e-3);
    }

    #[test]
    fn home_view_shows_world_bounds() {
        let cam = Camera::new();
        for (x, y) in [(-330.0, -190.0), (330.0, 190.0), (0.0, 0.0)] {
            let s = cam.world_to_screen(Vec2::new(x, y));
            assert!(s.x >= 0.0 && s.x <= VIEW_W, "x {x} -> {}", s.x);
            assert!(s.y >= 0.0 && s.y <= VIEW_H, "y {y} -> {}", s.y);
        }
    }

    #[test]
    fn anchored_zoom_keeps_world_point_under_cursor() {
        let mut cam = Camera::new();
        let anchor = Vec2::new(500.0, 120.0);
        let before = cam.screen_to_world(anchor);
        assert!(cam.zoom_step(1, anchor));
        assert_eq!(cam.target.zoom, 1.25);
        // Target pose keeps the anchor world point fixed.
        let after = (anchor - VIEW_CENTER) / cam.target.zoom + cam.target.center;
        assert!(after.distance(before) < 1e-3);
        assert!(cam.zoom_step(-1, anchor));
        assert!(cam.zoom_step(-1, anchor));
        assert_eq!(cam.target.zoom, 0.75);
        assert!(cam.zoom_step(1, anchor));
        assert_eq!(cam.target.zoom, 1.0);
    }

    #[test]
    fn zoom_steps_are_quantized_and_bounded() {
        let mut cam = Camera::new();
        for _ in 0..10 {
            cam.zoom_step(-1, VIEW_CENTER);
        }
        assert_eq!(cam.target.zoom, 0.5);
        for _ in 0..10 {
            cam.zoom_step(1, VIEW_CENTER);
        }
        assert_eq!(cam.target.zoom, 2.0);
    }

    #[test]
    fn flight_eases_to_target_and_finishes() {
        let mut cam = Camera::new();
        let to = CameraPose::new(Vec2::new(60.0, -20.0), 1.5);
        cam.fly_to(to, 0.5, false);
        assert!(cam.is_flying());
        let mut finished = false;
        for _ in 0..100 {
            if cam.update(1.0 / 60.0) {
                finished = true;
                break;
            }
        }
        assert!(finished);
        assert_eq!(cam.current, to);
        assert_eq!(cam.target, to);
        assert!(!cam.is_flying());
    }

    #[test]
    fn pan_cancels_flight_and_pose_looking_at_places_point() {
        let mut cam = Camera::new();
        cam.fly_to(CameraPose::new(Vec2::new(100.0, 0.0), 1.0), 1.0, false);
        cam.pan(Vec2::new(5.0, 0.0));
        assert!(!cam.is_flying());

        let pose = Camera::pose_looking_at(Vec2::new(100.0, 50.0), Vec2::new(280.0, 225.0), 1.25);
        let mut cam2 = Camera::new();
        cam2.set_pose(pose, true);
        let s = cam2.world_to_screen(Vec2::new(100.0, 50.0));
        assert!((s.x - 280.0).abs() < 1e-3);
        assert!((s.y - 225.0).abs() < 1e-3);
    }

    #[test]
    fn parallax_layers_move_less_than_main_layer() {
        let mut cam = Camera::new();
        cam.set_pose(CameraPose::new(Vec2::new(100.0, 0.0), 1.0), true);
        let main = cam.layer_to_screen(Vec2::new(10.0, 0.0), 1.0);
        let far = cam.layer_to_screen(Vec2::new(10.0, 0.0), 0.2);
        assert!(main.x < far.x);
        assert!((main.x - 270.0).abs() < 1e-3);
        assert!((far.x - 350.0).abs() < 1e-3);
    }

    #[test]
    fn pose_array_roundtrip_and_clamp() {
        let p = CameraPose::new(Vec2::new(12.5, -8.0), 1.25);
        let back = CameraPose::from_array(p.to_array()).unwrap();
        assert_eq!(back, p);
        assert!(CameraPose::from_array([f32::NAN, 0.0, 1.0]).is_none());
        assert!(CameraPose::from_array([0.0, 0.0, -1.0]).is_none());
        let c = CameraPose::new(Vec2::new(5000.0, -5000.0), 99.0).clamped();
        assert!(c.center.x <= 700.0 && c.center.y >= -520.0);
        assert_eq!(c.zoom, 2.0);
    }
}
