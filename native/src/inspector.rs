use crate::theme::*;
use eframe::egui::*;
use rpf9_explorer::{
    picture::{Picture, thumbnail},
    session::Preview,
    types::{ImageData, Item, Texture},
    viewport::Viewport,
    worker::{ImageRequest, Purpose},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previous_detail_never_replaces_new_selection_or_model() {
        let ctx = Context::default();
        let mut p = Inspector::default();
        p.ready(Preview::Textures(vec![
            Texture {
                key: 1,
                ..Default::default()
            },
            Texture {
                key: 2,
                ..Default::default()
            },
        ]));
        let old = p.request(&[0, 1]).unwrap();
        p.pick(1, 0);
        p.received(&ctx, old, Err("stale".into()));
        assert!(!p.message.contains("stale"));
        let new = p.request(&[0, 1]).unwrap();
        assert_eq!((new.key, new.purpose), (2, Purpose::Detail));
        p.back();
        p.received(&ctx, new, Err("closed".into()));
        assert!(p.detail.is_none() && p.message.is_empty());
        assert_eq!(p.request(&[1]).unwrap().purpose, Purpose::Thumbnail);
    }
}

#[derive(Default)]
pub struct Inspector {
    pub item: Option<Item>,
    pub viewport: Viewport,
    pub message: String,
    pub textures: Vec<Texture>,
    pub triangles: usize,
    pub mapped: usize,
    pub thumb: HashMap<u64, Result<TextureHandle, String>>,
    pub detail: Option<usize>,
    pub image: Option<Arc<ImageData>>,
    pictures: Picture,
    warning: String,
    flat: bool,
    alpha: bool,
    layer: u32,
    query: String,
    filtered: Vec<usize>,
    order: VecDeque<u64>,
    maps: VecDeque<ImageRequest>,
    busy: Option<ImageRequest>,
    next_detail: Option<ImageRequest>,
    reset_scroll: bool,
}
impl Inspector {
    pub fn clear(&mut self) {
        self.viewport.clear();
        *self = Self {
            flat: self.flat,
            alpha: self.alpha,
            ..Self::default()
        };
    }
    pub fn select(&mut self, item: Item) {
        self.clear();
        self.message = if item.container() {
            "Double-click to browse this item."
        } else if item.textures() || item.model() {
            "Reading preview…"
        } else {
            "No visual preview for this file type."
        }
        .into();
        self.item = Some(item);
    }
    pub fn ready(&mut self, preview: Preview) {
        self.message.clear();
        match preview {
            Preview::Model(model) => {
                self.triangles = model.meshes.iter().map(|m| m.indices.len() / 3).sum();
                self.warning = model.warnings.join("\n");
                let mut mapped = HashSet::new();
                let keys: Vec<_> = model
                    .meshes
                    .iter()
                    .filter_map(|m| m.diffuse)
                    .filter(|k| mapped.insert(*k))
                    .take(256)
                    .collect();
                let limit = match keys.len() {
                    0..=16 => 1024,
                    17..=64 => 512,
                    _ => 256,
                };
                self.maps = keys
                    .into_iter()
                    .map(|key| ImageRequest {
                        purpose: Purpose::Map,
                        key,
                        limit,
                        layer: 0,
                    })
                    .collect();
                self.textures = model.textures.clone();
                self.textures.sort_by_key(|t| {
                    (
                        !mapped.contains(&t.key),
                        t.roles.iter().all(|s| s.starts_with("0x")),
                    )
                });
                self.viewport.set_model(model);
            }
            Preview::Textures(list) => {
                self.textures = list;
                if self.textures.is_empty() {
                    self.message = "Empty texture dictionary".into()
                } else {
                    self.pick(0, 0)
                }
            }
        }
        self.reset_scroll = true;
        self.filtered = (0..self.textures.len()).collect();
    }
    fn filter(&mut self) {
        let q = self.query.trim().to_lowercase();
        self.filtered = self
            .textures
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                q.is_empty()
                    || t.name.to_lowercase().contains(&q)
                    || format!("{:016x}", t.key).contains(&q)
                    || t.roles.iter().any(|r| r.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect();
        self.reset_scroll = true;
    }
    pub fn pick(&mut self, index: usize, layer: u32) {
        self.layer = layer;
        self.detail = Some(index);
        self.message = "Decoding texture…".into();
        self.pictures.clear();
        self.image = None;
        self.next_detail = Some(ImageRequest {
            key: self.textures[index].key,
            limit: 4096,
            layer,
            purpose: Purpose::Detail,
        });
    }
    pub fn decoding(&self) -> bool {
        self.busy.is_some()
    }
    pub fn back(&mut self) {
        self.pictures.clear();
        self.detail = None;
        self.next_detail = None;
        self.image = None;
        self.message.clear();
    }
    pub fn request(&mut self, visible: &[usize]) -> Option<ImageRequest> {
        if self.busy.is_some() {
            return None;
        }
        let job = self
            .next_detail
            .take()
            .or_else(|| self.maps.pop_front())
            .or_else(|| {
                let key = visible
                    .iter()
                    .map(|&i| self.textures[i].key)
                    .find(|k| !self.thumb.contains_key(k))?;
                Some(ImageRequest {
                    key,
                    limit: 128,
                    layer: 0,
                    purpose: Purpose::Thumbnail,
                })
            });
        self.busy = job;
        job
    }
    pub fn received(
        &mut self,
        ctx: &Context,
        r: ImageRequest,
        result: Result<Arc<ImageData>, String>,
    ) {
        if self.busy != Some(r) {
            return;
        }
        self.busy = None;
        if r.purpose == Purpose::Detail {
            if self.detail.map(|i| self.textures[i].key) != Some(r.key) || self.layer != r.layer {
                return;
            }
            match &result {
                Ok(img) => {
                    self.pictures.set_image(ctx, img.clone());
                    self.message.clear();
                    self.image = Some(img.clone());
                }
                Err(reason) => self.message = format!("Texture unavailable\n\n{reason}"),
            }
        }
        if r.purpose == Purpose::Map
            && let Ok(img) = &result
        {
            self.viewport.set_texture(r.key, img.clone());
            self.mapped += 1;
        }
        if r.layer == 0 {
            if !self.thumb.contains_key(&r.key) {
                self.order.push_back(r.key);
                if self.order.len() > 384
                    && let Some(drop) = self.order.pop_front()
                {
                    self.thumb.remove(&drop);
                }
            }
            self.thumb
                .insert(r.key, result.map(|img| thumbnail(ctx, &img)));
        }
    }

    fn gallery(&mut self, ui: &mut Ui, visible: &mut Vec<usize>) {
        frame(PANEL, 12, 8).show(ui, |ui| {
            ui.horizontal(|ui| {
                let title = if self.triangles > 0 {
                    "Linked textures"
                } else {
                    "Textures"
                };
                ui.strong(format!("{title}   ·   {}", comma(self.filtered.len())));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let before = self.query.clone();
                    input(
                        ui,
                        &mut self.query,
                        (ui.available_width() - 36.).min(220.),
                        "Filter textures",
                        "textures",
                    );
                    if self.query != before {
                        self.filter();
                    }
                });
            });
        });
        let columns = (ui.available_width() / 134.).floor().max(1.) as usize;
        let mut scroller = ScrollArea::vertical().id_salt("gallery").auto_shrink(false);
        if std::mem::take(&mut self.reset_scroll) {
            scroller = scroller.vertical_scroll_offset(0.);
        }
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut pick = None;
        scroller.show_rows(
            ui,
            112.,
            self.filtered.len().div_ceil(columns),
            |ui, range| {
                let w = (ui.available_width() / columns as f32).floor();
                for row in range {
                    let (line, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 112.), Sense::hover());
                    for col in 0..columns {
                        let Some(&index) = self.filtered.get(row * columns + col) else {
                            break;
                        };
                        visible.push(index);
                        let t = &self.textures[index];
                        let rect =
                            Rect::from_min_size(line.min + vec2(col as f32 * w, 0.), vec2(w, 112.))
                                .shrink(3.);
                        let response = ui
                            .interact(
                                rect,
                                ui.make_persistent_id(("image", index)),
                                Sense::click(),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand);
                        if response.clicked() {
                            pick = Some(index)
                        }
                        let p = ui.painter();
                        let active = self.detail == Some(index);
                        if active || response.hovered() {
                            p.rect_filled(rect, 6., if active { ACTIVE } else { HOVER });
                        }
                        let center = pos2(rect.center().x, rect.top() + 36.);
                        let mut tip = format!("{}\n{:016x}\n{}", t.name, t.key, t.roles.join(", "));
                        match self.thumb.get(&t.key) {
                            Some(Ok(tex)) => {
                                let size = tex.size_vec2() * (62. / tex.size_vec2().max_elem());
                                p.image(
                                    tex.id(),
                                    Rect::from_center_size(center, size),
                                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                    Color32::WHITE,
                                );
                            }
                            Some(Err(e)) => {
                                tip.push_str(&format!("\n{e}"));
                                p.text(
                                    center,
                                    Align2::CENTER_CENTER,
                                    "Unavailable",
                                    FontId::proportional(12.),
                                    WARN,
                                );
                            }
                            None => {
                                p.rect_filled(
                                    Rect::from_center_size(center, Vec2::splat(56.)),
                                    5.,
                                    HOVER,
                                );
                            }
                        }
                        let name = if t.name.is_empty() {
                            t.roles
                                .iter()
                                .find(|r| !r.starts_with("0x"))
                                .or_else(|| t.roles.first())
                                .map(String::as_str)
                                .unwrap_or("Texture")
                        } else {
                            &t.name
                        };
                        let mut row_rect = Rect::from_min_size(
                            rect.min + vec2(4., 69.),
                            vec2(rect.width() - 8., 17.),
                        );
                        text(p, row_rect, Align2::CENTER_CENTER, name, 13., TEXT);
                        if !t.roles.is_empty() {
                            row_rect = row_rect.translate(vec2(0., 16.));
                            text(
                                p,
                                row_rect,
                                Align2::CENTER_CENTER,
                                &format!("{:016x}", t.key),
                                12.,
                                MUTED,
                            );
                        }
                        response.on_hover_text(tip.trim());
                    }
                }
            },
        );
        if let Some(i) = pick {
            self.pick(i, 0)
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            if let Some(index) = self.detail {
                if self.triangles > 0
                    && ui
                        .button("Model")
                        .on_hover_text("Return to the 3D view")
                        .clicked()
                {
                    self.back();
                    return;
                }
                if let Some(image) = &self.image {
                    let info = format!(
                        "{} × {}  ·  {}",
                        image.original_width, image.original_height, image.format
                    );
                    let hint = format!(
                        "{}\nPreview {} × {}\n{:016x}",
                        image.source, image.width, image.height, self.textures[index].key
                    );
                    ui.label(RichText::new(info).size(12.).color(MUTED))
                        .on_hover_text(hint);
                    if image.layers > 1 {
                        let mut n = self.layer + 1;
                        if ui
                            .add(
                                DragValue::new(&mut n)
                                    .prefix("Layer ")
                                    .range(1..=image.layers),
                            )
                            .changed()
                        {
                            self.pick(index, n - 1);
                        }
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Fit").clicked() {
                        self.pictures.fit()
                    }
                    if ui.button("1:1").clicked() {
                        self.pictures.actual()
                    }
                    ui.toggle_value(&mut self.alpha, "Alpha");
                });
            } else {
                ui.label(
                    RichText::new(format!("{} triangles", comma(self.triangles)))
                        .size(13.)
                        .color(MUTED),
                );
                if !self.warning.is_empty() {
                    ui.colored_label(WARN, "Partial")
                        .on_hover_text(&self.warning);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Reset").clicked() {
                        self.viewport.reset()
                    }
                    let mut show = !self.flat;
                    if ui.toggle_value(&mut show, "Textures").changed() {
                        self.flat = !show
                    }
                });
            }
        });
    }

    pub fn show(&mut self, ui: &mut Ui) -> Option<ImageRequest> {
        let mut visible = Vec::new();
        if !self.textures.is_empty() {
            TopBottomPanel::bottom("linked")
                .resizable(true)
                .default_height(268.)
                .min_height(158.)
                .max_height((ui.available_height() - 192.).max(158.))
                .frame(frame(CANVAS, 0, 0))
                .show_inside(ui, |ui| self.gallery(ui, &mut visible));
        }
        if self.triangles > 0 || self.detail.is_some() {
            TopBottomPanel::bottom("controls")
                .exact_height(40.)
                .frame(frame(PANEL, 10, 0))
                .show_inside(ui, |ui| self.controls(ui));
        }
        TopBottomPanel::top("asset")
            .exact_height(39.)
            .frame(frame(PANEL, 13, 0))
            .show_inside(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if let Some(item) = &self.item {
                        ui.label(RichText::new(item.type_label()).size(12.).color(TEAL));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if item.size > 0 {
                                ui.label(RichText::new(size(item.size)).color(MUTED).size(12.));
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(Label::new(RichText::new(item.leaf()).strong()).truncate())
                                    .on_hover_text(&item.name);
                            });
                        });
                    } else {
                        ui.strong("Preview");
                    }
                });
            });
        if self.detail.is_some() && self.image.is_some() {
            self.pictures.show(ui, self.alpha);
        } else if self.triangles > 0 && self.detail.is_none() {
            self.viewport.show(ui, !self.flat);
        } else {
            let message = if self.message.is_empty() {
                "Select a model or texture dictionary to preview it here."
            } else {
                self.message.as_str()
            };
            let area = ui.available_rect_before_wrap();
            let galley = ui.painter().layout(
                message.into(),
                FontId::proportional(14.),
                MUTED,
                (area.width() - 40.).max(100.),
            );
            ui.painter()
                .galley(area.center() - galley.size() * 0.5, galley, MUTED);
        }
        self.request(&visible)
    }
}
