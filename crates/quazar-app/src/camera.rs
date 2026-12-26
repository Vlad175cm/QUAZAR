//! Orbit / fly camera for the QUAZAR 3D universe.
//!
//! The camera orbits a movable `target` point with spherical coordinates
//! `(yaw, pitch, distance)` and a vertical field of view. It supports:
//! - mouse-drag orbit (with a little inertia),
//! - pan (grab-the-scene semantics) via middle-drag or Shift+left-drag,
//! - smooth multiplicative zoom (wheel), clamped to `1.5..=4000`,
//! - WASD movement of the target relative to the camera yaw, Q/E down/up,
//!   Shift = ×3 speed, Space = brake (damps all velocities),
//! - Home = smoothly fly back to the home pose,
//! - smooth `fly_to(pose, duration)` flights (used for focusing stars/projects).
//!
//! Units: world units for distance/target, radians for yaw/pitch/fov, pixels for
//! pointer deltas. See `camera.rs` tests for numerical invariants.

use glam::{Mat4, Vec2, Vec3};

pub use crate::scene3d::CameraFrame;

const fn deg(d: f32) -> f32 {
    d * (std::f32::consts::PI / 180.0)
}

/// Default target point (slightly above the black hole).
pub const HOME_TARGET: Vec3 = Vec3::new(0.0, 0.2, 0.0);
/// Default yaw (radians).
pub const HOME_YAW: f32 = 0.0;
/// Default pitch: 6.5° above the disk plane (camera y ≈ 2.35 at home distance).
pub const HOME_PITCH: f32 = deg(6.5);
/// Default distance from target.
pub const HOME_DISTANCE: f32 = 19.0;
/// Default vertical field of view in degrees.
pub const HOME_FOV_Y: f32 = 46.0;

/// Closest allowed distance to the target.
pub const MIN_DISTANCE: f32 = 1.5;
/// Farthest allowed distance to the target.
pub const MAX_DISTANCE: f32 = 4000.0;
/// Pitch clamp: ±85° (keeps `look_at` stable at the poles).
pub const MIN_PITCH: f32 = deg(-85.0);
/// Pitch clamp upper bound.
pub const MAX_PITCH: f32 = deg(85.0);
/// FOV clamp in degrees.
pub const MIN_FOV_Y: f32 = 20.0;
/// FOV clamp in degrees.
pub const MAX_FOV_Y: f32 = 80.0;
/// World-space far plane (models/stars never exceed this).
pub const FAR_PLANE: f32 = 20000.0;

/// Orbit speed: radians per pixel of drag.
const ORBIT_SENSITIVITY: f32 = 0.0055;
/// Log-distance change per "wheel notch" (positive zoom = closer).
const ZOOM_STEP: f32 = 0.13;
/// Time constant-ish rate for zoom smoothing (1/s).
const ZOOM_RESPONSE: f32 = 18.0;

/// Immutable description of a camera pose (useful for save/restore and flights).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPose {
    pub target: Vec3,
    /// Azimuth around +Y; 0 puts the camera on the +Z side looking toward -Z.
    pub yaw: f32,
    /// Elevation above the XZ plane (positive = camera above target).
    pub pitch: f32,
    /// Distance between camera and target.
    pub distance: f32,
    /// Vertical field of view in degrees.
    pub fov_y: f32,
}

impl CameraPose {
    /// Default cinematic view of the black hole (see module constants).
    pub fn home() -> Self {
        Self {
            target: HOME_TARGET,
            yaw: HOME_YAW,
            pitch: HOME_PITCH,
            distance: HOME_DISTANCE,
            fov_y: HOME_FOV_Y,
        }
    }

    /// World-space camera position for this pose.
    pub fn position(&self) -> Vec3 {
        let cp = self.pitch.cos();
        self.target
            + Vec3::new(self.yaw.sin() * cp, self.pitch.sin(), self.yaw.cos() * cp) * self.distance
    }

    /// Normalized view direction (from camera toward target).
    pub fn forward(&self) -> Vec3 {
        (self.target - self.position()).normalize_or_zero()
    }

    /// Normalized right vector (camera +X).
    pub fn right(&self) -> Vec3 {
        self.forward().cross(Vec3::Y).normalize_or_zero()
    }

    /// Normalized up vector (camera +Y).
    pub fn up(&self) -> Vec3 {
        self.right().cross(self.forward())
    }

    /// Clamp pitch, distance and fov into their valid ranges.
    pub fn clamped(mut self) -> Self {
        self.pitch = self.pitch.clamp(MIN_PITCH, MAX_PITCH);
        self.distance = self.distance.clamp(MIN_DISTANCE, MAX_DISTANCE);
        self.fov_y = self.fov_y.clamp(MIN_FOV_Y, MAX_FOV_Y);
        if !self.target.is_finite() {
            self.target = HOME_TARGET;
        }
        if !self.yaw.is_finite() {
            self.yaw = HOME_YAW;
        }
        self
    }

    /// Depth near plane: scaled with distance for good depth precision, but
    /// never so far that objects between camera and target get clipped.
    pub fn near(&self) -> f32 {
        (self.distance * 0.01).clamp(0.02, 20.0)
    }
}

/// Per-frame user intent fed to [`OrbitCamera::update`].
///
/// The app fills this from egui input (see `app.rs`). All deltas are in screen
/// pixels / wheel notches for the current frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraInput {
    /// Orbit drag delta in pixels (pointer movement this frame).
    pub orbit_delta: Vec2,
    /// Pan drag delta in pixels (pointer movement this frame).
    pub pan_delta: Vec2,
    /// Zoom in "notches": positive = zoom in, negative = zoom out.
    pub zoom: f32,
    /// Local horizontal movement axis: `+1` = right (D), `-1` = left (A).
    pub move_right: f32,
    /// Vertical movement axis: `+1` = up (E), `-1` = down (Q).
    pub move_up: f32,
    /// Local horizontal forward axis toward where the camera looks: `+1` = W, `-1` = S.
    pub move_forward: f32,
    /// Shift: ×3 movement speed.
    pub boost: bool,
    /// Space: brake / damp all velocities (disables acceleration for this frame).
    pub brake: bool,
    /// Home: start a smooth flight back to [`CameraPose::home`].
    pub home: bool,
}

impl CameraInput {
    /// Any direct manual camera manipulation this frame (cancels an active flight).
    pub fn is_manual(&self) -> bool {
        self.orbit_delta != Vec2::ZERO
            || self.pan_delta != Vec2::ZERO
            || self.zoom != 0.0
            || self.move_right != 0.0
            || self.move_up != 0.0
            || self.move_forward != 0.0
            || self.brake
    }
}

struct Flight {
    from: CameraPose,
    to: CameraPose,
    elapsed: f32,
    duration: f32,
}

/// Mutable orbit camera state (pose + inertia + optional flight animation).
pub struct OrbitCamera {
    pose: CameraPose,
    /// Target log-distance for smooth zoom (synced to `pose.distance` otherwise).
    zoom_log: f32,
    /// Smoothed target translation velocity (world units / s).
    vel_target: Vec3,
    /// Smoothed angular velocity (yaw, pitch rad/s) from drag inertia.
    vel_orbit: Vec2,
    flight: Option<Flight>,
    /// Smoothed camera motion energy 0..1 (sent to the shader for subtle disk glow).
    energy: f32,
    /// Last known viewport in physical pixels (for pixel→world pan conversion).
    viewport_px: Vec2,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self::home()
    }
}

impl OrbitCamera {
    /// Camera at the default home pose.
    pub fn home() -> Self {
        let pose = CameraPose::home();
        Self {
            pose,
            zoom_log: pose.distance.ln(),
            vel_target: Vec3::ZERO,
            vel_orbit: Vec2::ZERO,
            flight: None,
            energy: 0.0,
            viewport_px: Vec2::new(1440.0, 900.0),
        }
    }

    /// Camera at an arbitrary pose (flight cancelled, velocities cleared).
    pub fn at_pose(pose: CameraPose) -> Self {
        let mut cam = Self::home();
        cam.set_pose(pose);
        cam
    }

    /// Current pose.
    pub fn pose(&self) -> CameraPose {
        self.pose
    }

    /// Jump to a pose immediately, cancelling flights and inertia.
    pub fn set_pose(&mut self, pose: CameraPose) {
        self.pose = pose.clamped();
        self.zoom_log = self.pose.distance.ln();
        self.vel_target = Vec3::ZERO;
        self.vel_orbit = Vec2::ZERO;
        self.flight = None;
    }

    /// Change the vertical field of view (degrees, clamped) immediately,
    /// keeping the target, yaw, pitch and distance. An active flight keeps its
    /// path but adopts the new FOV.
    pub fn set_fov(&mut self, fov_y: f32) {
        self.pose.fov_y = fov_y.clamp(MIN_FOV_Y, MAX_FOV_Y);
        if let Some(flight) = &mut self.flight {
            flight.to.fov_y = self.pose.fov_y;
        }
    }

    /// Smoothly fly to `pose` over `duration` seconds (clamped, min 0.05 s).
    /// Manual input during the flight cancels it (see [`Self::cancel_flight`]).
    pub fn fly_to(&mut self, pose: CameraPose, duration: f32) {
        let to = pose.clamped();
        let duration = duration.max(0.05);
        self.vel_target = Vec3::ZERO;
        self.vel_orbit = Vec2::ZERO;
        self.flight = Some(Flight {
            from: self.pose,
            to,
            elapsed: 0.0,
            duration,
        });
    }

    /// Cancel an active flight, keeping the camera where it currently is.
    pub fn cancel_flight(&mut self) {
        self.flight = None;
        self.zoom_log = self.pose.distance.ln();
    }

    /// Whether a `fly_to` flight is currently running.
    pub fn is_flying(&self) -> bool {
        self.flight.is_some()
    }

    /// Smoothed motion energy `0..1`.
    pub fn energy(&self) -> f32 {
        self.energy
    }

    /// Update the viewport (physical pixels) used for pan/zoom conversions.
    /// Call once per frame before [`Self::update`].
    pub fn set_viewport(&mut self, viewport_px: Vec2) {
        self.viewport_px = viewport_px.max(Vec2::splat(1.0));
    }

    /// Advance the camera by `dt` seconds.
    ///
    /// When `enabled` is false (e.g. a UI element wants the pointer/keyboard),
    /// new input is ignored, but active flights and existing inertia continue.
    pub fn update(&mut self, dt: f32, input: &CameraInput, enabled: bool) {
        let dt = dt.clamp(0.0, 0.1);
        if dt <= 0.0 {
            return;
        }
        let inp = if enabled {
            *input
        } else {
            CameraInput::default()
        };

        // Home button: fly back to the default pose (holding it does not
        // restart an in-progress flight to home).
        if inp.home
            && !self
                .flight
                .as_ref()
                .is_some_and(|f| f.to == CameraPose::home())
        {
            self.fly_to(CameraPose::home(), 1.0);
        }

        // Active flight: advance it, or cancel on manual input.
        if self.flight.is_some() {
            if enabled && input.is_manual() {
                self.cancel_flight();
            } else {
                let mut done = false;
                let mut energy_boost = 0.0;
                if let Some(flight) = &mut self.flight {
                    flight.elapsed += dt;
                    let k = (flight.elapsed / flight.duration).clamp(0.0, 1.0);
                    let e = smootherstep(k);
                    self.pose = lerp_pose(flight.from, flight.to, e);
                    energy_boost = 0.30 * (1.0 - k);
                    if k >= 1.0 {
                        self.pose = flight.to;
                        done = true;
                    }
                }
                self.vel_target = Vec3::ZERO;
                self.vel_orbit = Vec2::ZERO;
                self.zoom_log = self.pose.distance.ln();
                let decay = (-5.0 * dt).exp();
                self.energy = (self.energy * decay).max(energy_boost.min(1.0));
                if done {
                    self.flight = None;
                    self.energy *= decay;
                }
                return;
            }
        }

        let fov_rad = self.pose.fov_y.to_radians();
        let right = Vec3::new(self.pose.yaw.cos(), 0.0, -self.pose.yaw.sin());
        let forward_h = Vec3::new(-self.pose.yaw.sin(), 0.0, -self.pose.yaw.cos());

        // --- Orbit drag (grab-the-scene: drag right rotates view right, drag down tilts up) ---
        if inp.orbit_delta != Vec2::ZERO {
            let d_yaw = -inp.orbit_delta.x * ORBIT_SENSITIVITY;
            let d_pitch = inp.orbit_delta.y * ORBIT_SENSITIVITY;
            self.pose.yaw += d_yaw;
            self.pose.pitch = (self.pose.pitch + d_pitch).clamp(MIN_PITCH, MAX_PITCH);
            // Remember a fraction of the drag velocity so a flick glides briefly
            // (kept subtle: a fast 100 px/frame flick adds ≈ 10–15° of coast).
            let inst = (Vec2::new(d_yaw / dt, d_pitch / dt) * 0.25)
                .clamp(Vec2::splat(-2.5), Vec2::splat(2.5));
            self.vel_orbit = self.vel_orbit.lerp(inst, 0.35);
        } else {
            let damp = (-8.5 * dt).exp();
            self.vel_orbit *= damp;
            if self.vel_orbit.length_squared() < 1e-5 {
                self.vel_orbit = Vec2::ZERO;
            }
            if !inp.brake {
                self.pose.yaw += self.vel_orbit.x * dt;
                self.pose.pitch =
                    (self.pose.pitch + self.vel_orbit.y * dt).clamp(MIN_PITCH, MAX_PITCH);
            }
        }
        if self.pose.yaw > std::f32::consts::TAU || self.pose.yaw < -std::f32::consts::TAU {
            self.pose.yaw = self.pose.yaw.rem_euclid(std::f32::consts::TAU);
        }

        // --- Pan (grab-the-scene semantics): move the target in the camera plane ---
        if inp.pan_delta != Vec2::ZERO {
            let cam_right = self.pose.right();
            let cam_up = self.pose.up();
            let world_per_px =
                2.0 * self.pose.distance * (fov_rad * 0.5).tan() / self.viewport_px.y.max(1.0);
            self.pose.target +=
                (-cam_right * inp.pan_delta.x + cam_up * inp.pan_delta.y) * world_per_px;
            // Panning is direct; stop residual WASD glide so it does not fight the drag.
            self.vel_target = Vec3::ZERO;
        }

        // --- Keyboard / WASD movement of the target, velocity smoothed ---
        let wish_dir =
            right * inp.move_right + Vec3::Y * inp.move_up + forward_h * inp.move_forward;
        let wish = wish_dir.normalize_or_zero();
        let base_speed = (self.pose.distance * 0.6).clamp(2.5, 1200.0);
        let speed = base_speed * if inp.boost { 3.0 } else { 1.0 };
        let desired_vel = wish * speed;

        if inp.brake {
            let damp = (-9.0 * dt).exp();
            self.vel_target *= damp;
            self.vel_orbit *= damp;
            // Stop residual zoom glide as well.
            self.zoom_log = self.pose.distance.ln();
        } else {
            let accel = 1.0 - (-7.0 * dt).exp();
            self.vel_target += (desired_vel - self.vel_target) * accel;
            let max_v = speed * 1.25 + 0.01;
            if self.vel_target.length() > max_v {
                self.vel_target = self.vel_target.normalize() * max_v;
            }
        }
        self.pose.target += self.vel_target * dt;

        // --- Smooth multiplicative zoom (smooth in log-distance) ---
        if inp.zoom != 0.0 {
            let lo = MIN_DISTANCE.ln();
            let hi = MAX_DISTANCE.ln();
            self.zoom_log = (self.zoom_log - inp.zoom * ZOOM_STEP).clamp(lo, hi);
        }
        {
            let cur = self.pose.distance.ln();
            let k = 1.0 - (-ZOOM_RESPONSE * dt).exp();
            let mut next = cur + (self.zoom_log - cur) * k;
            if (self.zoom_log - next).abs() < 1e-4 {
                next = self.zoom_log;
            }
            let lo = MIN_DISTANCE.ln();
            let hi = MAX_DISTANCE.ln();
            self.pose.distance = next.clamp(lo, hi).exp();
        }

        // Clamp pose invariants (target stays unbounded).
        self.pose.pitch = self.pose.pitch.clamp(MIN_PITCH, MAX_PITCH);
        self.pose.distance = self.pose.distance.clamp(MIN_DISTANCE, MAX_DISTANCE);
        self.pose.fov_y = self.pose.fov_y.clamp(MIN_FOV_Y, MAX_FOV_Y);

        // --- Motion energy for the shader (subtle disk brightening while moving) ---
        let move_speed = self.vel_target.length();
        let raw = (move_speed / base_speed).min(1.0)
            + (self.vel_orbit.length() * 0.12).min(0.6)
            + (inp.zoom.abs() * 0.8).min(0.5)
            + (inp.orbit_delta.length() * 0.01).min(0.5);
        let target_energy = raw.clamp(0.0, 1.0);
        let ek = 1.0 - (-5.0 * dt).exp();
        self.energy += (target_energy - self.energy) * ek;
    }

    /// World → view matrix (right-handed, Y up).
    pub fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.pose.position(), self.pose.target, Vec3::Y)
    }

    /// Projection matrix (right-handed, depth `0..1` for wgpu).
    pub fn projection(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh(
            self.pose.fov_y.to_radians(),
            aspect.max(0.01),
            self.pose.near(),
            FAR_PLANE,
        )
    }

    /// `projection * view`.
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        self.projection(aspect) * self.view_matrix()
    }

    /// Build the GPU camera frame for the given aspect ratio and viewport size (physical px).
    pub fn frame(&self, aspect: f32, viewport_px: [f32; 2]) -> CameraFrame {
        let view = self.view_matrix();
        let proj = self.projection(aspect);
        let vp = proj * view;
        CameraFrame {
            view_proj: vp.to_cols_array_2d(),
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            view: view.to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
            cam_pos: self.pose.position().to_array(),
            viewport: viewport_px,
            fov_y: self.pose.fov_y.to_radians(),
            energy: self.energy,
        }
    }

    /// Ray through a screen pixel: `(origin, normalized direction)`.
    ///
    /// `pos_px` is in physical pixels with origin at the top-left; `screen_px`
    /// is the viewport size in physical pixels.
    pub fn screen_ray(&self, pos_px: Vec2, screen_px: Vec2) -> (Vec3, Vec3) {
        let origin = self.pose.position();
        let aspect = screen_px.x / screen_px.y.max(1.0);
        let inv = self.view_projection(aspect).inverse();
        let ndc = Vec3::new(
            (pos_px.x / screen_px.x.max(1.0)) * 2.0 - 1.0,
            1.0 - (pos_px.y / screen_px.y.max(1.0)) * 2.0,
            1.0,
        );
        let far_h = inv * ndc.extend(1.0);
        let far = if far_h.w.abs() > 1e-6 {
            far_h.truncate() / far_h.w
        } else {
            origin + self.pose.forward() * 100.0
        };
        (origin, (far - origin).normalize_or_zero())
    }

    /// Project a world point to screen pixels.
    ///
    /// Returns `None` when the point is behind the camera (clip `w <= 0`).
    /// `ScreenPoint::pos` uses top-left origin in physical pixels; check
    /// `in_front` / your own viewport bounds for visibility.
    pub fn world_to_screen(
        &self,
        world: Vec3,
        aspect: f32,
        screen_px: Vec2,
    ) -> Option<ScreenPoint> {
        let clip = self.view_projection(aspect) * world.extend(1.0);
        if clip.w <= 1e-4 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        let pos = Vec2::new(
            (ndc.x * 0.5 + 0.5) * screen_px.x,
            (0.5 - ndc.y * 0.5) * screen_px.y,
        );
        Some(ScreenPoint {
            pos,
            ndc,
            depth: ndc.z,
            in_front: ndc.z >= 0.0 && ndc.z <= 1.0,
        })
    }
}

/// Result of [`OrbitCamera::world_to_screen`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenPoint {
    /// Position in physical pixels, origin top-left, y down.
    pub pos: Vec2,
    /// Normalized device coordinates (`z` in `0..1` = between near and far planes).
    pub ndc: Vec3,
    /// Clip-space depth in `0..1` (near → far).
    pub depth: f32,
    /// True if the point lies between the near and far planes.
    pub in_front: bool,
}

fn smootherstep(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * k * (k * (k * 6.0 - 15.0) + 10.0)
}

fn lerp_pose(a: CameraPose, b: CameraPose, t: f32) -> CameraPose {
    let mut dyaw = b.yaw - a.yaw;
    while dyaw > std::f32::consts::PI {
        dyaw -= std::f32::consts::TAU;
    }
    while dyaw < -std::f32::consts::PI {
        dyaw += std::f32::consts::TAU;
    }
    CameraPose {
        target: a.target.lerp(b.target, t),
        yaw: a.yaw + dyaw * t,
        pitch: a.pitch + (b.pitch - a.pitch) * t,
        // Geometric interpolation makes zoom flights feel uniform.
        distance: (a.distance.ln() + (b.distance.ln() - a.distance.ln()) * t).exp(),
        fov_y: a.fov_y + (b.fov_y - a.fov_y) * t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(cam: &mut OrbitCamera, input: CameraInput, seconds: f32, enabled: bool) {
        let dt = 1.0 / 60.0;
        let n = (seconds / dt).round() as u32;
        for _ in 0..n {
            cam.update(dt, &input, enabled);
        }
    }

    #[test]
    fn home_pose_matches_proto() {
        let cam = OrbitCamera::home();
        let pose = cam.pose();
        let pos = pose.position();
        assert!((pos.y - 2.35).abs() < 0.02, "camera y = {}", pos.y);
        assert!((pos.z - 18.87).abs() < 0.02, "camera z = {}", pos.z);
        assert!((pose.distance - 19.0).abs() < 1e-4);
        assert!((HOME_PITCH.to_degrees() - 6.5).abs() < 1e-4);
        assert_eq!(pose.target, Vec3::new(0.0, 0.2, 0.0));
        assert_eq!(pose.fov_y, 46.0);
    }

    #[test]
    fn projection_maps_target_to_screen_center() {
        let cam = OrbitCamera::home();
        let aspect = 1.6;
        let screen = Vec2::new(1440.0, 900.0);
        let pose = cam.pose();
        let sp = cam
            .world_to_screen(pose.target, aspect, screen)
            .expect("target in front");
        assert!((sp.pos.x - 720.0).abs() < 0.5, "x = {}", sp.pos.x);
        assert!((sp.pos.y - 450.0).abs() < 0.5, "y = {}", sp.pos.y);
        assert!(sp.in_front);
    }

    #[test]
    fn world_to_screen_behind_camera_is_none() {
        let cam = OrbitCamera::home();
        let behind = cam.pose().position() + Vec3::new(0.0, 0.0, 5.0);
        assert!(cam
            .world_to_screen(behind, 1.6, Vec2::new(1440.0, 900.0))
            .is_none());
    }

    #[test]
    fn screen_ray_matches_world_to_screen() {
        let cam = OrbitCamera::home();
        let aspect = 1440.0 / 900.0;
        let screen = Vec2::new(1440.0, 900.0);
        let world = Vec3::new(3.0, 1.0, -2.0);
        let sp = cam.world_to_screen(world, aspect, screen).unwrap();
        let (origin, dir) = cam.screen_ray(sp.pos, screen);
        let to_point = (world - origin).normalize();
        assert!(
            dir.dot(to_point) > 0.9999,
            "ray mismatch: {}",
            dir.dot(to_point)
        );
    }

    #[test]
    fn drag_orbit_changes_yaw_and_clamps_pitch() {
        let mut cam = OrbitCamera::home();
        let input = CameraInput {
            orbit_delta: Vec2::new(100.0, 0.0),
            ..Default::default()
        };
        cam.update(1.0 / 60.0, &input, true);
        assert!(cam.pose().yaw < 0.0, "drag right should decrease yaw");
        // Pitch clamps at ±85°.
        for _ in 0..200 {
            cam.update(
                1.0 / 60.0,
                &CameraInput {
                    orbit_delta: Vec2::new(0.0, 2000.0),
                    ..Default::default()
                },
                true,
            );
        }
        assert!(cam.pose().pitch <= MAX_PITCH + 1e-5);
        assert!(cam.pose().pitch > MIN_PITCH);
    }

    #[test]
    fn zoom_clamps_and_is_smooth() {
        let mut cam = OrbitCamera::home();
        let input = CameraInput {
            zoom: 2.0,
            ..Default::default()
        };
        let before = cam.pose().distance;
        cam.update(1.0 / 60.0, &input, true);
        let after_one = cam.pose().distance;
        assert!(after_one < before, "zoom in should reduce distance");
        assert!(
            after_one > before * 0.7,
            "single-frame zoom should be smoothed, not instant"
        );
        run(&mut cam, input, 12.0, true);
        assert!((cam.pose().distance - MIN_DISTANCE).abs() < 1e-3);
        let out = CameraInput {
            zoom: -4.0,
            ..Default::default()
        };
        run(&mut cam, out, 30.0, true);
        assert!((cam.pose().distance - MAX_DISTANCE).abs() < 1e-2);
    }

    #[test]
    fn wasd_moves_target_relative_to_yaw_and_brakes() {
        let mut cam = OrbitCamera::home();
        let w = CameraInput {
            move_forward: 1.0,
            ..Default::default()
        };
        run(&mut cam, w, 1.0, true);
        let t = cam.pose().target;
        assert!(
            t.z < -3.0,
            "W should move toward -Z at yaw 0, target = {t:?}"
        );
        assert!(t.x.abs() < 1e-3);
        // Braking stops residual velocity quickly.
        let brake = CameraInput {
            brake: true,
            ..Default::default()
        };
        run(&mut cam, brake, 0.4, true);
        let z_after_brake = cam.pose().target.z;
        run(&mut cam, CameraInput::default(), 0.5, true);
        assert!((cam.pose().target.z - z_after_brake).abs() < 0.05);
        // Boost is faster.
        let mut cam2 = OrbitCamera::home();
        let shift_w = CameraInput {
            move_forward: 1.0,
            boost: true,
            ..Default::default()
        };
        run(&mut cam2, shift_w, 0.5, true);
        assert!(cam2.pose().target.z < cam.pose().target.z);
    }

    #[test]
    fn pan_moves_target_in_camera_plane() {
        let mut cam = OrbitCamera::home();
        cam.set_viewport(Vec2::new(1440.0, 900.0));
        let input = CameraInput {
            pan_delta: Vec2::new(100.0, 0.0),
            ..Default::default()
        };
        cam.update(1.0 / 60.0, &input, true);
        let t = cam.pose().target;
        assert!(
            t.x < -0.05,
            "drag right should move target left, target = {t:?}"
        );
        assert!(
            (t.y - HOME_TARGET.y).abs() < 1e-4,
            "pan must keep target in camera plane, y = {}",
            t.y
        );
    }

    #[test]
    fn fly_to_reaches_pose_and_is_cancelled_by_manual_input() {
        let mut cam = OrbitCamera::home();
        let dest = CameraPose {
            target: Vec3::new(4.0, 2.0, -30.0),
            yaw: 0.7,
            pitch: 0.3,
            distance: 8.0,
            fov_y: 46.0,
        };
        cam.fly_to(dest, 0.5);
        assert!(cam.is_flying());
        run(&mut cam, CameraInput::default(), 0.25, true);
        assert!(cam.is_flying());
        assert!(cam.pose().target.distance(dest.target) > 0.1);
        run(&mut cam, CameraInput::default(), 0.5, true);
        assert!(!cam.is_flying());
        assert!((cam.pose().distance - dest.distance).abs() < 1e-3);
        assert!(cam.pose().target.distance(dest.target) < 1e-3);

        // Manual input cancels a flight.
        cam.fly_to(CameraPose::home(), 1.0);
        run(
            &mut cam,
            CameraInput {
                zoom: 1.0,
                ..Default::default()
            },
            0.1,
            true,
        );
        assert!(!cam.is_flying());
    }

    #[test]
    fn home_input_flies_back_home() {
        let mut cam = OrbitCamera::home();
        cam.set_pose(CameraPose {
            target: Vec3::new(10.0, 4.0, -40.0),
            yaw: 1.2,
            pitch: 0.4,
            distance: 60.0,
            fov_y: 46.0,
        });
        run(
            &mut cam,
            CameraInput {
                home: true,
                ..Default::default()
            },
            1.5,
            true,
        );
        let pose = cam.pose();
        assert!(pose.target.distance(HOME_TARGET) < 1e-3);
        assert!((pose.distance - HOME_DISTANCE).abs() < 1e-3);
        assert!((pose.yaw - HOME_YAW).abs() < 1e-3);
    }

    #[test]
    fn disabled_input_is_ignored_but_flight_continues() {
        let mut cam = OrbitCamera::home();
        let before = cam.pose();
        let input = CameraInput {
            orbit_delta: Vec2::new(50.0, 10.0),
            zoom: 3.0,
            move_forward: 1.0,
            ..Default::default()
        };
        run(&mut cam, input, 0.2, false);
        assert_eq!(cam.pose(), before);
        cam.fly_to(CameraPose::home(), 0.2);
        // Even with enabled=false a flight keeps animating.
        run(&mut cam, input, 0.3, false);
        assert!(!cam.is_flying());
    }

    #[test]
    fn frame_matrices_are_consistent() {
        let cam = OrbitCamera::home();
        let f = cam.frame(1.6, [1440.0, 900.0]);
        let vp = Mat4::from_cols_array_2d(&f.view_proj);
        let inv = Mat4::from_cols_array_2d(&f.inv_view_proj);
        let prod = vp * inv;
        let id = Mat4::IDENTITY;
        for i in 0..4 {
            for j in 0..4 {
                assert!((prod.col(i)[j] - id.col(i)[j]).abs() < 1e-3);
            }
        }
        assert_eq!(f.viewport, [1440.0, 900.0]);
        // Camera ray from frame's inv_view_proj agrees with screen_ray.
        let ndc = Vec3::new(0.3, -0.2, 1.0);
        let far_h = inv * ndc.extend(1.0);
        let far = far_h.truncate() / far_h.w;
        let dir = (far - Vec3::from_array(f.cam_pos)).normalize();
        let sp = Vec2::new((ndc.x * 0.5 + 0.5) * 1440.0, (0.5 - ndc.y * 0.5) * 900.0);
        let (_, ray) = cam.screen_ray(sp, Vec2::new(1440.0, 900.0));
        assert!(dir.dot(ray) > 0.9999);
    }
}
