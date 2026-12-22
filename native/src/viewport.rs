//! Z-up, orthographic inspection of a single model. Keep the viewport alive
//! while displaying a linked texture so returning to the model keeps the pose.
mod gpu;
mod shaders;
#[cfg(test)]
mod tests;

use crate::types::{ImageData, Model};
use anyhow::{Result, ensure};
use eframe::{egui, glow};
use glam::{Mat4, Vec2, Vec3, Vec4};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy)]
struct Camera {
    center: Vec3,
    radius: f32,
    shape: Vec3,
    fit: Vec2,
    yaw: f32,
    pitch: f32,
    scale: f32,
    offset: Vec2,
}

impl Camera {
    fn new(low: Vec3, high: Vec3) -> Self {
        let half = (high - low) * 0.5;
        let radius = half.length().max(1e-6);
        let mut camera = Self {
            center: low + half,
            radius,
            shape: half / radius,
            fit: Vec2::ONE,
            yaw: 0.,
            pitch: 0.,
            scale: 1.,
            offset: Vec2::ZERO,
        };
        camera.reset();
        camera
    }

    fn from_model(model: &Model) -> Self {
        let mut low = Vec3::splat(f32::INFINITY);
        let mut high = Vec3::splat(f32::NEG_INFINITY);
        for mesh in &model.meshes {
            for vertex in &mesh.vertices {
                let p = Vec3::from_array(vertex.pos);
                low = low.min(p);
                high = high.max(p);
            }
        }
        if !low.is_finite() || !(high - low).length().is_finite() {
            return Self::new(-Vec3::ONE, Vec3::ONE);
        }
        Self::new(low, high)
    }

    fn reset(&mut self) {
        self.yaw = 123_f32.to_radians();
        self.pitch = 18_f32.to_radians();
        self.scale = 1.;
        self.offset = Vec2::ZERO;
        // Project the bounding box only at the opening angle. Repeating this
        // while orbiting would zoom the view as the silhouette changes.
        let [right, up, _] = self.basis();
        self.fit = Vec2::new(right.abs().dot(self.shape), up.abs().dot(self.shape));
    }

    fn orbit(&mut self, delta: Vec2) {
        self.yaw = (self.yaw - delta.x * 0.009).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + delta.y * 0.009).clamp(-1.565, 1.565);
    }

    fn pan(&mut self, delta: Vec2, size: Vec2) {
        self.offset += delta * Vec2::new(2., -2.) / size.max(Vec2::ONE);
    }

    fn zoom(&mut self, steps: f32) {
        self.scale = (self.scale * 1.16_f32.powf(steps.clamp(-80., 80.))).clamp(0.08, 100.);
    }

    fn basis(&self) -> [Vec3; 3] {
        let (s, c) = self.yaw.sin_cos();
        let (p, q) = self.pitch.sin_cos();
        [
            Vec3::new(c, s, 0.),
            Vec3::new(-s * p, c * p, q),
            Vec3::new(s * q, -c * q, p),
        ]
    }

    fn frame(&self, size: Vec2) -> Vec2 {
        let size = size.max(Vec2::ONE);
        let span = (self.fit / size)
            .max_element()
            .max(0.05 / size.min_element());
        size * (span / (0.84 * self.scale))
    }

    fn matrix(&self, size: Vec2) -> Mat4 {
        let [right, up, eye] = self.basis();
        let frame = self.frame(size);
        let row = |axis: Vec3, zoom: f32, offset: f32| {
            let axis = axis * (zoom / self.radius);
            axis.extend(offset - axis.dot(self.center))
        };
        Mat4::from_cols(
            row(right, frame.x.recip(), self.offset.x),
            row(up, frame.y.recip(), self.offset.y),
            row(eye, -0.8, 0.),
            Vec4::W,
        )
        .transpose()
    }
}

fn validate_image(image: &ImageData) -> Result<()> {
    ensure!(
        image.width > 0
            && image.height > 0
            && image.width <= 16384
            && image.height <= 16384
            && image.rgba.len() == image.width as usize * image.height as usize * 4,
        "Invalid RGBA preview dimensions"
    );
    Ok(())
}

#[derive(Default)]
struct State {
    pending: Option<Arc<Model>>,
    textures: HashMap<u64, Arc<ImageData>>,
    gpu: gpu::Scene,
    error: Option<String>,
}

#[derive(Default)]
pub struct Viewport {
    camera: Option<Camera>,
    keys: HashSet<u64>,
    state: Arc<Mutex<State>>,
}

impl Viewport {
    pub fn set_model(&mut self, model: Arc<Model>) {
        self.clear();
        self.camera = Some(Camera::from_model(&model));
        self.keys
            .extend(model.meshes.iter().filter_map(|m| m.diffuse));
        self.state.lock().unwrap().pending = Some(model);
    }

    pub fn set_texture(&mut self, key: u64, image: Arc<ImageData>) {
        if self.keys.contains(&key) {
            self.state.lock().unwrap().textures.insert(key, image);
        }
    }

    pub fn reset(&mut self) {
        if let Some(camera) = &mut self.camera {
            camera.reset();
        }
    }

    // Call from the eframe UI thread with the window's GL context current.
    pub fn clear(&mut self) {
        self.camera = None;
        self.keys.clear();
        let mut state = self.state.lock().unwrap();
        state.gpu.clear();
        state.error = None;
        state.pending = None;
        state.textures.clear();
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        self.clear();
        self.state.lock().unwrap().gpu.destroy(gl);
    }

    pub fn error(&self) -> Option<String> {
        self.state.lock().unwrap().error.clone()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, textured: bool) {
        if let Some(error) = self.error() {
            ui.colored_label(
                egui::Color32::LIGHT_RED,
                format!("3D preview unavailable. {error}"),
            );
            return;
        }
        let Some(camera) = &mut self.camera else {
            return;
        };
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        if !rect.is_positive() || !ui.is_rect_visible(rect) {
            return;
        }
        let delta = response.drag_delta();
        let motion = Vec2::new(delta.x, delta.y);
        if response.double_clicked() {
            camera.reset();
        } else if response.dragged_by(egui::PointerButton::Primary) {
            camera.orbit(motion);
        } else if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            camera.pan(motion, Vec2::new(rect.width(), rect.height()));
        }
        if response.hovered() {
            ui.input_mut(|input| {
                camera.zoom(input.smooth_scroll_delta.y / 40.);
                input.smooth_scroll_delta.y = 0.;
            });
        }
        let cursor = if response.dragged() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::Grab
        };
        response.on_hover_cursor(cursor);
        let camera = *camera;
        let state = Arc::clone(&self.state);
        let ctx = ui.ctx().clone();
        let paint = egui_glow::CallbackFn::new(move |info, painter| {
            let viewport = info.viewport_in_pixels();
            let size = Vec2::new(viewport.width_px as f32, viewport.height_px as f32);
            let mut state = state.lock().unwrap();
            let State {
                pending,
                textures,
                gpu,
                error,
            } = &mut *state;
            if error.is_some() {
                return;
            }
            if let Err(e) = gpu.paint(
                painter.gl(),
                pending.take(),
                textures,
                camera,
                size,
                textured,
            ) {
                gpu.destroy(painter.gl());
                *error = Some(format!("{e:#}"));
                ctx.request_repaint();
            }
        });
        // Scissor the depth clear to the visible portion of this widget.
        ui.painter().with_clip_rect(rect).add(egui::PaintCallback {
            rect,
            callback: Arc::new(paint),
        });
    }
}
