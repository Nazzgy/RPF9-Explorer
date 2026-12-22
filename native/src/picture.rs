//! Top-down RGBA inspection. Keep the unpremultiplied source so switching
//! back from alpha mode can recover colours stored under zero alpha.
use crate::types::ImageData;
use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use std::sync::Arc;

const FILTER: TextureOptions = TextureOptions {
    magnification: egui::TextureFilter::Nearest,
    ..TextureOptions::LINEAR
};

fn valid(data: &ImageData) -> bool {
    (1..=4096).contains(&data.width)
        && (1..=4096).contains(&data.height)
        && data.rgba.len() == data.width as usize * data.height as usize * 4
}

fn pixels(data: &ImageData, alpha: bool) -> ColorImage {
    let size = [data.width as usize, data.height as usize];
    if alpha {
        return ColorImage::from_rgba_unmultiplied(size, &data.rgba);
    }
    ColorImage {
        size,
        pixels: data
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| Color32::from_rgb(p[0], p[1], p[2]))
            .collect(),
    }
}

fn downsample(data: &ImageData) -> ColorImage {
    if !valid(data) {
        return ColorImage::new([1, 1], Color32::TRANSPARENT);
    }
    let [w, h] = [data.width as usize, data.height as usize];
    let longest = w.max(h);
    if longest <= 96 {
        return pixels(data, false);
    }
    let [tw, th] = [w, h].map(|n| ((n * 96 + longest / 2) / longest).max(1));
    let mut image = ColorImage::new([tw, th], Color32::BLACK);
    for y in 0..th {
        for x in 0..tw {
            let mut rgb = [0u32; 3];
            let mut n = 0;
            for row in y * h / th..(y + 1) * h / th {
                let start = (row * w + x * w / tw) * 4;
                let end = (row * w + (x + 1) * w / tw) * 4;
                for p in data.rgba[start..end].as_chunks::<4>().0 {
                    for i in 0..3 {
                        rgb[i] += p[i] as u32;
                    }
                    n += 1;
                }
            }
            let [r, g, b] = rgb.map(|c| ((c + n / 2) / n) as u8);
            image[(x, y)] = Color32::from_rgb(r, g, b);
        }
    }
    image
}

pub fn thumbnail(ctx: &egui::Context, data: &ImageData) -> TextureHandle {
    ctx.load_texture("thumbnail", downsample(data), TextureOptions::LINEAR)
}

#[derive(Default)]
pub struct Picture {
    data: Option<Arc<ImageData>>,
    image: Option<TextureHandle>,
    checker: Option<TextureHandle>,
    alpha: bool,
    // None means fit, otherwise physical display pixels per texel.
    scale: Option<f32>,
    offset: Vec2,
}

impl Picture {
    pub fn set_image(&mut self, ctx: &egui::Context, data: Arc<ImageData>) {
        if self
            .data
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, &data))
        {
            return;
        }
        self.clear();
        if valid(&data) {
            self.image =
                Some(ctx.load_texture("texture preview", pixels(&data, self.alpha), FILTER));
            self.data = Some(data);
        }
    }

    pub fn clear(&mut self) {
        self.image = None;
        self.data = None;
        self.fit();
    }

    pub fn fit(&mut self) {
        self.scale = None;
        self.offset = Vec2::ZERO;
    }

    pub fn actual(&mut self) {
        self.scale = Some(1.);
        self.offset = Vec2::ZERO;
    }

    fn target(&self, frame: Rect, size: Vec2, ppp: f32) -> Rect {
        let fit = (frame.size() - Vec2::splat(24.)).max(Vec2::splat(1.)) / size;
        let scale = self.scale.map_or(fit.min_elem(), |s| s / ppp);
        Rect::from_center_size(frame.center() + self.offset, size * scale)
    }

    fn zoom(&mut self, rect: Rect, point: Pos2, steps: f32, size: Vec2, ppp: f32) {
        let old = rect.width() * ppp / size.x;
        let new = (old * 1.2f32.powf(steps.clamp(-40., 40.))).clamp(0.0001, 8192.);
        self.offset += (point - rect.center()) * (1. - new / old);
        self.scale = Some(new);
    }

    pub fn show(&mut self, ui: &mut egui::Ui, alpha: bool) {
        let (frame, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        if !frame.is_positive() || !ui.is_rect_visible(frame) {
            return;
        }
        let painter = ui.painter_at(frame);
        painter.rect_filled(frame, 0., Color32::from_rgb(22, 27, 35));
        let (Some(data), Some(image)) = (&self.data, &mut self.image) else {
            return;
        };
        if alpha != self.alpha {
            image.set(pixels(data, alpha), FILTER);
            self.alpha = alpha;
        }
        let size = image.size_vec2();
        let id = image.id();
        let ppp = ui.ctx().pixels_per_point();
        if response.double_clicked() {
            self.fit();
        } else if response.dragged_by(egui::PointerButton::Primary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            self.offset += response.drag_delta();
        }
        if let Some(point) = response.hover_pos() {
            let scroll = ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.y));
            if scroll != 0. {
                self.zoom(
                    self.target(frame, size, ppp),
                    point,
                    scroll / 40.,
                    size,
                    ppp,
                );
            }
        }
        let cursor = if response.dragged() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::Grab
        };
        response.on_hover_cursor(cursor);
        let rect = self.target(frame, size, ppp);
        if !rect.intersects(frame) {
            return;
        }
        if alpha {
            let checker = self.checker.get_or_insert_with(|| {
                let dark = Color32::from_rgb(48, 56, 68);
                let light = Color32::from_rgb(66, 75, 88);
                ui.ctx().load_texture(
                    "alpha checker",
                    ColorImage {
                        size: [2, 2],
                        pixels: vec![light, dark, dark, light],
                    },
                    TextureOptions::NEAREST_REPEAT,
                )
            });
            let area = rect.intersect(frame);
            let uv = Rect::from_min_size(Pos2::ZERO, area.size() / 20.);
            painter.image(checker.id(), area, uv, Color32::WHITE);
        }
        painter.image(
            id,
            rect,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> ImageData {
        ImageData {
            width: 256,
            height: 128,
            rgba: [
                [255, 0, 0, 0].repeat(256 * 64),
                [0, 0, 255, 255].repeat(256 * 64),
            ]
            .concat(),
            ..Default::default()
        }
    }

    #[test]
    fn packed_rgb_orientation_and_thumbnail() {
        let data = fixture();
        let image = pixels(&data, false);
        assert_eq!(image[(0, 0)], Color32::RED);
        assert_eq!(image[(0, 127)], Color32::BLUE);
        assert_eq!(pixels(&data, true)[(0, 0)], Color32::TRANSPARENT);
        let small = downsample(&data);
        assert_eq!(small.size, [96, 48]);
        assert_eq!(small[(0, 0)], Color32::RED);
        assert_eq!(small[(95, 47)], Color32::BLUE);
    }

    #[test]
    fn fit_is_centered_and_zoom_preserves_cursor_texel() {
        let mut picture = Picture::default();
        let frame = Rect::from_min_size(egui::pos2(45., 32.), egui::vec2(320., 100.));
        let size = egui::vec2(256., 128.);
        let fit = picture.target(frame, size, 1.);
        assert_eq!(fit.center(), frame.center());
        assert_eq!(fit.size(), egui::vec2(152., 76.));
        picture.actual();
        let actual = picture.target(frame, size, 2.);
        assert_eq!(actual.size(), size / 2.);
        let point = actual.center() + egui::vec2(22., 14.);
        let uv = |r: Rect| (point - r.min) / r.size();
        picture.zoom(actual, point, 3., size, 2.);
        let zoomed = picture.target(frame, size, 2.);
        assert!(zoomed.width() > actual.width());
        assert!((uv(zoomed) - uv(actual)).length() < 1e-5);
        picture.fit();
        assert_eq!(picture.target(frame, size, 1.), fit);
    }

    #[test]
    fn redraw_does_not_upload_again_and_clear_drops_image() {
        let ctx = egui::Context::default();
        let mut picture = Picture::default();
        picture.set_image(&ctx, Arc::new(fixture()));
        let mut draw = |alpha| {
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| picture.show(ui, alpha));
            });
            frame.textures_delta.set.len()
        };
        assert!(draw(false) > 0);
        assert_eq!(draw(false), 0);
        assert!(draw(true) > 0);
        assert_eq!(draw(true), 0);
        picture.clear();
        assert!(picture.data.is_none() && picture.image.is_none());
    }
}
