use eframe::egui::*;
use rpf9_explorer::types::{Item, Kind};

pub const BG: Color32 = Color32::from_rgb(16, 20, 26);
pub const PANEL: Color32 = Color32::from_rgb(24, 30, 38);
pub const CANVAS: Color32 = Color32::from_rgb(21, 26, 33);
pub const RULE: Color32 = Color32::from_rgb(46, 57, 70);
pub const HOVER: Color32 = Color32::from_rgb(35, 47, 59);
pub const ACTIVE: Color32 = Color32::from_rgb(32, 67, 63);
pub const TEAL: Color32 = Color32::from_rgb(100, 224, 193);
pub const TEXT: Color32 = Color32::from_rgb(226, 234, 242);
pub const MUTED: Color32 = Color32::from_rgb(161, 177, 197);
pub const PURPLE: Color32 = Color32::from_rgb(184, 158, 255);
pub const GOLD: Color32 = Color32::from_rgb(235, 192, 115);
pub const BLUE: Color32 = Color32::from_rgb(120, 186, 255);
pub const WARN: Color32 = Color32::from_rgb(249, 173, 124);

pub fn configure(ctx: &Context) {
    let mut visuals = Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.panel_fill = PANEL;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = BG;
    visuals.selection.bg_fill = ACTIVE;
    visuals.selection.stroke = Stroke::new(1.0_f32, TEAL);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, RULE);
    visuals.widgets.inactive.weak_bg_fill = HOVER;
    visuals.widgets.inactive.bg_fill = HOVER;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, RULE);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, TEAL);
    visuals.widgets.hovered.weak_bg_fill = RULE;
    ctx.set_visuals(visuals);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(6., 4.);
        s.spacing.button_padding = vec2(10., 6.);
        s.spacing.interact_size.y = 26.;
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(14.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(14.));
        s.animation_time = 0.08;
    });
}
pub fn frame(fill: Color32, h: i8, v: i8) -> Frame {
    Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(h, v))
}
pub fn primary(ui: &mut Ui, caption: &str) -> Response {
    ui.add(
        Button::new(RichText::new(caption).strong().color(BG))
            .fill(TEAL)
            .corner_radius(5),
    )
}
// Draw arrows geometrically. The bundled eframe font lacks several arrow glyphs.
pub fn arrow(ui: &mut Ui, delta: isize, enabled: bool) -> Response {
    let (r, mut response) = ui.allocate_exact_size(
        Vec2::splat(28.),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter();
    if enabled {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
        if response.hovered() {
            p.rect_filled(r, 5., HOVER);
        }
    }
    let d = if delta == 0 {
        Vec2::UP
    } else {
        vec2(delta as f32, 0.)
    };
    let s = Stroke::new(
        1.6_f32,
        if enabled {
            TEXT
        } else {
            Color32::from_gray(94)
        },
    );
    p.line_segment([r.center() - d * 7., r.center() + d * 7.], s);
    chevron(p, r.center() + d * 4.5, d, s);
    response
}
pub fn chevron(p: &Painter, c: Pos2, d: Vec2, s: Stroke) {
    let a = c - d * 2.5;
    p.add(Shape::line(
        vec![a + d.rot90() * 5., c + d * 2.5, a - d.rot90() * 5.],
        s,
    ));
}
pub fn count(n: usize, noun: &str) -> String {
    format!("{} {noun}{}", comma(n), if n == 1 { "" } else { "s" })
}
pub fn comma(n: usize) -> String {
    let raw = n.to_string();
    let mut result = String::new();
    for (i, c) in raw.chars().enumerate() {
        if i > 0 && (raw.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(c)
    }
    result
}
pub fn size(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let mut f = n as f64;
    for unit in ["KiB", "MiB", "GiB", "TiB"] {
        f /= 1024.;
        if f < 1024. || unit == "TiB" {
            return format!("{f:.1} {unit}");
        }
    }
    unreachable!()
}

pub fn logo(ui: &mut Ui, w: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(w), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, w * 0.23, TEAL);
    let at = |x: f32, y: f32| r.min + vec2(x, y) * (w / 24.);
    let s = Stroke::new(w / 14., BG);
    p.add(Shape::closed_line(
        vec![at(5., 8.), at(12., 4.5), at(19., 8.), at(12., 11.5)],
        s,
    ));
    for y in [12., 16.] {
        p.add(Shape::line(
            vec![at(5., y), at(12., y + 3.5), at(19., y)],
            s,
        ));
    }
}
pub fn icon(p: &Painter, c: Pos2, item: &Item) {
    let at = |x, y| c + vec2(x, y);
    let paint = |v: Vec<Pos2>, color: Color32, closed| {
        let s = Stroke::new(1.35_f32, color);
        p.add(if closed {
            Shape::closed_line(v, s)
        } else {
            Shape::line(v, s)
        });
    };
    if item.kind == Kind::Folder {
        paint(
            vec![
                at(-8., -6.),
                at(-2., -6.),
                at(0., -4.),
                at(8., -4.),
                at(8., 6.),
                at(-8., 6.),
            ],
            GOLD,
            true,
        );
        paint(vec![at(-8., -2.), at(8., -2.)], GOLD, false);
    } else if matches!(item.kind, Kind::Archive { .. }) || item.model() {
        let rgb = if item.model() { BLUE } else { TEAL };
        paint(
            vec![
                at(0., -8.),
                at(7., -4.),
                at(7., 4.),
                at(0., 8.),
                at(-7., 4.),
                at(-7., -4.),
            ],
            rgb,
            true,
        );
        paint(vec![at(-7., -4.), c, at(7., -4.)], rgb, false);
        paint(vec![c, at(0., 8.)], rgb, false);
    } else if item.textures() || item.kind == Kind::Stores {
        p.rect_stroke(
            Rect::from_center_size(c, Vec2::splat(15.)),
            2.,
            Stroke::new(1.4_f32, PURPLE),
            StrokeKind::Inside,
        );
        p.circle_filled(at(-3., -3.), 1.4, PURPLE);
        paint(
            vec![
                at(-7., 5.),
                at(-2., 1.),
                at(0., 3.),
                at(4., -2.),
                at(7., 2.),
            ],
            PURPLE,
            false,
        );
    } else {
        paint(
            vec![
                at(-5., -7.),
                at(1., -7.),
                at(5., -3.),
                at(5., 7.),
                at(-5., 7.),
            ],
            MUTED,
            true,
        );
        for y in [0., 3.] {
            paint(vec![at(-2., y), at(2., y)], MUTED, false);
        }
    }
}
pub fn text(p: &Painter, rect: Rect, align: Align2, value: &str, px: f32, color: Color32) {
    if rect.width() <= 1. {
        return;
    }
    let mut job = text::LayoutJob::simple_singleline(value.into(), FontId::proportional(px), color);
    job.wrap = epaint::text::TextWrapping {
        max_width: rect.width(),
        max_rows: 1,
        break_anywhere: true,
        ..Default::default()
    };
    let galley = p.layout_job(job);
    let pos = align.align_size_within_rect(galley.size(), rect).min;
    p.galley(pos, galley, color);
}
pub fn input(ui: &mut Ui, query: &mut String, width: f32, hint: &str, id: &str) -> Response {
    let response = ui.add_sized(
        [width.max(72.), 28.],
        TextEdit::singleline(query)
            .id_salt(id)
            .hint_text(hint)
            .margin(Margin::symmetric(8, 6)),
    );
    if !query.is_empty() && ui.small_button("×").on_hover_text("Clear filter").clicked() {
        query.clear();
    }
    response
}
