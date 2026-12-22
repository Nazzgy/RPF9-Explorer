use crate::{inspector::Inspector, theme::*};
use eframe::egui::*;
use rpf9_explorer::{
    catalog::find_game,
    types::{Item, Listing, Location, Sort},
    worker::{Action, Library, Output, Worker},
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

#[derive(Default)]
struct History {
    items: Vec<Location>,
    pos: usize,
}
impl History {
    fn visit(&mut self, path: &Location, index: Option<usize>) {
        if let Some(i) = index {
            self.pos = i;
            return;
        }
        if self.items.get(self.pos) == Some(path) {
            return;
        }
        self.items.truncate(self.pos + 1);
        self.items.push(path.clone());
        if self.items.len() > 256 {
            self.items.remove(0);
        }
        self.pos = self.items.len() - 1;
    }
    fn relative(&self, delta: isize) -> Option<usize> {
        self.pos
            .checked_add_signed(delta)
            .filter(|i| *i < self.items.len())
    }
}

pub struct App {
    pub worker: Worker,
    pub library: Option<Library>,
    pub listing: Listing,
    pub rows: Vec<Item>,
    pub inspector: Inspector,
    pub query: String,
    pub loading: bool,
    pub status: String,
    pub focus_row: Option<usize>,
    history: History,
    branches: HashMap<Location, Vec<Item>>,
    collapsed: HashSet<Location>,
    selection: Option<usize>,
    sort: Sort,
    desc: bool,
    find: bool,
    failed: bool,
}

impl App {
    pub fn new(ctx: &Context) -> Self {
        configure(ctx);
        Self {
            worker: Worker::spawn(ctx.clone()),
            library: None,
            listing: Listing::default(),
            rows: vec![],
            inspector: Inspector::default(),
            query: String::new(),
            loading: false,
            status: String::new(),
            focus_row: None,
            history: History::default(),
            branches: HashMap::new(),
            collapsed: HashSet::new(),
            selection: None,
            sort: Sort::Name,
            desc: false,
            find: false,
            failed: false,
        }
    }
    fn note(&mut self, status: &str) {
        self.status = status.to_string();
        self.failed = false;
    }
    fn error(&mut self, e: String) {
        self.failed = true;
        self.status = e.clone();
        self.inspector.message = e;
        self.loading = false;
    }
    fn reset_preview(&mut self) {
        self.worker.cancel();
        self.selection = None;
        self.inspector.clear();
    }
    pub fn open(&mut self, source: PathBuf) {
        if self.loading {
            return;
        }
        if !source.exists() {
            return self.error("The selected path does not exist.".into());
        }
        let mut root = find_game(&source, self.library.as_ref().map(|l| l.root.as_path()));
        if root.is_none() && source.is_file() {
            root = rfd::FileDialog::new()
                .set_title("Select the matching GTA VI installation folder")
                .pick_folder();
        }
        let Some(root) = root else {
            return self.error("Choose the game folder containing game_*_master.exe.".into());
        };
        self.reset_preview();
        self.note("Opening archives and texture stores…");
        self.loading = true;
        self.worker.post(Action::Open { source, root });
    }
    fn choose(&mut self, folder: bool) {
        if self.loading {
            return;
        }
        let dialog = rfd::FileDialog::new();
        let choice = if folder {
            dialog
                .set_title("Choose the GTA VI installation folder")
                .pick_folder()
        } else {
            dialog
                .set_title("Open an RPF9 archive")
                .add_filter("RPF9 archives", &["rpf"])
                .pick_file()
        };
        if let Some(source) = choice {
            self.open(source)
        }
    }
    pub fn browse(&mut self, path: Location, index: Option<usize>) {
        if self.loading {
            return;
        }
        self.reset_preview();
        self.note("Reading directory…");
        self.loading = true;
        self.worker.post(Action::Browse(path, index))
    }
    pub fn go(&mut self, delta: isize) {
        if let Some(i) = self.history.relative(delta) {
            self.browse(self.history.items[i].clone(), Some(i))
        }
    }
    fn up(&mut self) {
        let mut path = self.listing.location.clone();
        if path.pop().is_some() {
            self.browse(path, None)
        }
    }
    fn remember(&mut self, listing: &Listing) {
        let mut path = Location::new();
        for part in &listing.location {
            // Stores have their own root in the sidebar.
            if part != &Item::stores() && self.branches.get(&path).is_none_or(|v| !v.contains(part))
            {
                self.branches
                    .entry(path.clone())
                    .or_default()
                    .push(part.clone());
            }
            self.collapsed.remove(&path);
            path.push(part.clone());
        }
        let mut children = listing
            .items
            .iter()
            .filter(|i| i.container())
            .take(201)
            .cloned()
            .collect::<Vec<_>>();
        if children.len() <= 200 {
            children.sort_by_key(|r| r.name.to_lowercase());
            self.branches.insert(path.clone(), children);
        }
        self.collapsed.remove(&path);
    }
    fn display(&mut self, listing: Listing, index: Option<usize>) {
        self.loading = false;
        self.history.visit(&listing.location, index);
        self.remember(&listing);
        self.listing = listing;
        self.query.clear();
        self.selection = None;
        self.rebuild();
        self.note("Double-click an archive or folder to open it.");
    }
    pub fn rebuild(&mut self) {
        self.rows = self.listing.rows(&self.query, self.sort, self.desc);
        self.focus_row = Some(0);
    }
    pub fn select(&mut self, index: usize) {
        if self.loading || index >= self.rows.len() {
            return;
        }
        self.worker.cancel();
        let item = self.rows[index].clone();
        self.selection = Some(index);
        self.note(&match item.key() {
            Some(key) => format!("{key:016x}    {}", item.name),
            None => item.name.clone(),
        });
        self.inspector.select(item.clone());
        if item.model() || item.textures() {
            self.worker.post(Action::Select(item));
        }
    }
    pub fn activate(&mut self, index: usize) {
        if self.loading || index >= self.rows.len() {
            return;
        }
        let item = &self.rows[index];
        if item.container() {
            let mut path = self.listing.location.clone();
            path.push(item.clone());
            self.browse(path, None)
        } else if self.selection != Some(index) {
            self.select(index)
        }
    }
    pub fn pump(&mut self, ctx: &Context) {
        while let Some(reply) = self.worker.poll() {
            match reply {
                Err(e) => self.error(e),
                Ok(Output::Open(lib, listing)) => {
                    self.history = History::default();
                    self.branches.clear();
                    self.collapsed.clear();
                    self.remember(&Listing::new(vec![], lib.archives.clone()));
                    self.library = Some(lib);
                    self.display(listing, None)
                }
                Ok(Output::Browse(listing, i)) => self.display(listing, i),
                Ok(Output::Preview(preview)) => self.inspector.ready(preview),
                Ok(Output::Image(req, pixels)) => self.inspector.received(ctx, req, pixels),
            }
        }
    }

    fn keyboard(&mut self, ctx: &Context) {
        let path = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()));
        if let Some(source) = path {
            self.open(source)
        }
        if self.loading {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::O)) {
            self.choose(true)
        } else if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::O)) {
            self.choose(false)
        }
        if self.library.is_none() {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F)) {
            self.find = true
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowLeft))
            || ctx.input(|i| i.pointer.button_clicked(PointerButton::Extra1))
        {
            self.go(-1)
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowRight))
            || ctx.input(|i| i.pointer.button_clicked(PointerButton::Extra2))
        {
            self.go(1)
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowUp)) {
            self.up()
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Backspace)) {
            self.up()
        }
        if ctx.input(|i| i.key_pressed(Key::Enter))
            && let Some(i) = self.selection
        {
            self.activate(i)
        }
        let delta = ctx.input(|i| {
            i.key_pressed(Key::ArrowDown) as isize - i.key_pressed(Key::ArrowUp) as isize
        });
        if delta != 0 && !self.rows.is_empty() {
            let index = self
                .selection
                .map(|n| n.saturating_add_signed(delta))
                .unwrap_or(0)
                .min(self.rows.len() - 1);
            self.select(index);
            self.focus_row = Some(index);
        }
    }
    fn welcome(&mut self, ctx: &Context) {
        CentralPanel::default()
            .frame(frame(BG, 0, 0))
            .show(ctx, |ui| {
                let rect = Rect::from_center_size(ui.max_rect().center(), vec2(542., 310.));
                ui.painter().rect(
                    rect,
                    16.,
                    PANEL,
                    Stroke::new(1.0_f32, RULE),
                    StrokeKind::Inside,
                );
                let mut card = ui.new_child(
                    UiBuilder::new()
                        .max_rect(rect.shrink(24.))
                        .layout(Layout::top_down(Align::Center)),
                );
                card.add_space(7.);
                logo(&mut card, 54.);
                card.add_space(10.);
                card.label(RichText::new("RPF9 Explorer").size(30.).strong());
                card.add_space(3.);
                card.colored_label(MUTED, "Browse GTA VI archives, 3D models and textures.");
                card.add_space(20.);
                card.horizontal(|ui| {
                    ui.add_space(44.);
                    if ui
                        .add_enabled(
                            !self.loading,
                            Button::new(RichText::new("Open game folder").color(BG).strong())
                                .fill(TEAL)
                                .min_size(vec2(196., 42.)),
                        )
                        .clicked()
                    {
                        self.choose(true)
                    }
                    if ui
                        .add_enabled(
                            !self.loading,
                            Button::new("Open RPF file").min_size(vec2(196., 42.)),
                        )
                        .clicked()
                    {
                        self.choose(false)
                    }
                });
                card.add_space(10.);
                card.colored_label(
                    if self.failed { WARN } else { MUTED },
                    if self.status.is_empty() {
                        "Or drop a folder or an RPF9 archive here"
                    } else {
                        &self.status
                    },
                );
                if self.loading {
                    card.spinner();
                }
                ui.painter().text(
                    rect.center_bottom() + vec2(0., 26.),
                    Align2::CENTER_CENTER,
                    concat!(
                        "Rust v",
                        env!("CARGO_PKG_VERSION"),
                        "    ·    Read-only    ·    Windows x64"
                    ),
                    FontId::proportional(13.),
                    MUTED,
                );
            });
    }

    fn toolbar(&mut self, ctx: &Context) {
        TopBottomPanel::top("title")
            .exact_height(55.)
            .frame(frame(PANEL, 16, 0))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    logo(ui, 29.);
                    ui.add_space(4.);
                    ui.label(RichText::new("RPF9 Explorer").strong().size(19.));
                    ui.add_space(8.);
                    ui.label(
                        RichText::new(concat!("Rust v", env!("CARGO_PKG_VERSION")))
                            .size(12.)
                            .color(MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary(ui, "Game folder")
                            .on_hover_text("Ctrl+Shift+O")
                            .clicked()
                        {
                            self.choose(true)
                        }
                        if ui.button("Open RPF").on_hover_text("Ctrl+O").clicked() {
                            self.choose(false)
                        }
                        ui.add_space(10.);
                        ui.label(RichText::new("Read-only").color(TEAL).size(13.));
                        if self.loading {
                            ui.spinner();
                        }
                    })
                });
            });
        TopBottomPanel::top("navigation")
            .exact_height(49.)
            .frame(frame(PANEL, 12, 0))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    for (tooltip, delta) in [
                        ("Back  ·  Alt+Left", -1),
                        ("Forward  ·  Alt+Right", 1),
                        ("Up  ·  Alt+Up", 0),
                    ] {
                        let enabled = if delta == 0 {
                            !self.listing.location.is_empty()
                        } else {
                            self.history.relative(delta).is_some()
                        };
                        if arrow(ui, delta, enabled).on_hover_text(tooltip).clicked() {
                            if delta == 0 {
                                self.up()
                            } else {
                                self.go(delta)
                            }
                        }
                    }
                    let space = ui.available_width() - 282.;
                    let mut target = None;
                    ui.allocate_ui_with_layout(
                        vec2(space, 32.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let path = &self.listing.location;
                            let first = path.len().saturating_sub(4);
                            if ui.button("Archives").clicked() {
                                target = Some(vec![])
                            }
                            if first != 0 {
                                ui.colored_label(MUTED, "…");
                            }
                            for (n, item) in path.iter().enumerate().skip(first) {
                                ui.colored_label(MUTED, "/");
                                let w = (ui.available_width() / (path.len() - n) as f32 - 15.)
                                    .clamp(38., 260.);
                                let r = ui.add_sized(
                                    [
                                        w.min(
                                            ui.fonts(|f| {
                                                f.glyph_width(&FontId::proportional(14.), 'm')
                                            }) * item.leaf().len() as f32
                                                + 14.,
                                        ),
                                        28.,
                                    ],
                                    Button::new(item.leaf()).frame(false).truncate(),
                                );
                                if r.on_hover_text(&item.name).clicked() {
                                    target = Some(path[..=n].to_vec());
                                }
                            }
                        },
                    );
                    if let Some(path) = target {
                        self.browse(path, None)
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let before = self.query.clone();
                        let resp = input(
                            ui,
                            &mut self.query,
                            240.,
                            "Filter name or hash   ·   Ctrl+F",
                            "files",
                        );
                        if std::mem::take(&mut self.find) {
                            resp.request_focus()
                        }
                        if before != self.query && !self.loading {
                            self.reset_preview();
                            self.rebuild();
                            self.note("");
                        }
                    });
                });
            });
    }

    fn tree_row(&mut self, ui: &mut Ui, path: Location, depth: usize, open: &mut Option<Location>) {
        let active = path == self.listing.location;
        let has_children = self.branches.get(&path).is_some_and(|v| !v.is_empty());
        let expanded = !self.collapsed.contains(&path);
        let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::click());
        let x = r.left() + depth as f32 * 13. + 12.;
        let p = ui.painter();
        if active || response.hovered() {
            p.rect_filled(r, 0., if active { ACTIVE } else { HOVER });
        }
        if has_children {
            chevron(
                p,
                pos2(x, r.center().y),
                if expanded { Vec2::DOWN } else { Vec2::RIGHT } * 0.75,
                Stroke::new(1.4_f32, MUTED),
            );
        }
        let label = if let Some(row) = path.last() {
            icon(p, pos2(x + 19., r.center().y), row);
            row.leaf()
        } else {
            "Archives"
        };
        let left = if path.is_empty() { x + 13. } else { x + 34. };
        text(
            p,
            Rect::from_min_max(pos2(left, r.top()), r.max - vec2(5., 0.)),
            Align2::LEFT_CENTER,
            label,
            13.,
            if active { TEAL } else { TEXT },
        );
        if response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label)
            .clicked()
        {
            if has_children
                && ui
                    .ctx()
                    .pointer_interact_pos()
                    .is_some_and(|p| p.x < x + 10.)
            {
                if expanded {
                    self.collapsed.insert(path.clone());
                } else {
                    self.collapsed.remove(&path);
                }
            } else {
                *open = Some(path.clone());
            }
        }
        if has_children && expanded && depth < 30 {
            let children = self.branches.get(&path).cloned().unwrap_or_default();
            for entry in children {
                let mut child = path.clone();
                child.push(entry);
                self.tree_row(ui, child, depth + 1, open);
            }
        }
    }

    fn tree(&mut self, ctx: &Context) {
        let mut open = None;
        SidePanel::left("library")
            .resizable(true)
            .default_width(221.)
            .width_range(148. ..=340.)
            .frame(frame(PANEL, 0, 0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
                ui.painter().text(
                    r.left_center() + vec2(15., 0.),
                    Align2::LEFT_CENTER,
                    "LIBRARY",
                    FontId::proportional(12.),
                    MUTED,
                );
                ScrollArea::vertical()
                    .id_salt("library-tree")
                    .show(ui, |ui| {
                        self.tree_row(ui, vec![], 0, &mut open);
                        self.tree_row(ui, vec![Item::stores()], 0, &mut open);
                    });
            });
        if let Some(loc) = open {
            self.browse(loc, None)
        }
    }

    fn table(&mut self, ctx: &Context) {
        let available = ctx.available_rect().width();
        let mut selection = None;
        SidePanel::left("table")
            .resizable(true)
            .default_width(available * 0.41)
            .width_range(305. ..=(available - 386.).max(306.))
            .frame(frame(CANVAS, 0, 0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let width = ui.available_width();
                let columns = [0., width - 224., width - 85., width - 6.];
                let (header, _) = ui.allocate_exact_size(vec2(width, 38.), Sense::hover());
                ui.painter().rect_filled(header, 0., PANEL);
                for (i, (caption, col)) in [
                    ("Name", Sort::Name),
                    ("Type", Sort::Type),
                    ("Size", Sort::Size),
                ]
                .iter()
                .enumerate()
                {
                    let area = Rect::from_min_max(
                        header.min + vec2(columns[i], 0.),
                        header.left_bottom() + vec2(columns[i + 1], 0.),
                    );
                    let r = ui
                        .interact(area, ui.id().with(i), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    let title = ui.painter().text(
                        area.left_center() + vec2(10., 0.),
                        Align2::LEFT_CENTER,
                        caption,
                        FontId::proportional(13.),
                        if r.hovered() { TEAL } else { MUTED },
                    );
                    if self.sort == *col {
                        chevron(
                            ui.painter(),
                            title.right_center() + vec2(12., 0.),
                            if self.desc { Vec2::DOWN } else { Vec2::UP } * 0.8,
                            Stroke::new(1.35_f32, TEAL),
                        );
                    }
                    if r.clicked() {
                        self.desc = self.sort == *col && !self.desc;
                        self.sort = *col;
                        self.rebuild();
                        self.selection = self
                            .inspector
                            .item
                            .as_ref()
                            .and_then(|item| self.rows.iter().position(|r| r == item));
                        self.focus_row = self.selection.or(Some(0));
                    }
                }
                let mut scroll = ScrollArea::vertical()
                    .id_salt("files-table")
                    .auto_shrink(false);
                if let Some(row) = self.focus_row.take() {
                    scroll = scroll.vertical_scroll_offset(
                        (row as f32 * 32. - ui.available_height() / 2.).max(0.),
                    );
                }
                if self.rows.is_empty() {
                    ui.add_space(25.);
                    ui.vertical_centered(|ui| {
                        ui.colored_label(MUTED, "No matching entries");
                    });
                }
                scroll.show_rows(ui, 32., self.rows.len(), |ui, range| {
                    for i in range {
                        let item = &self.rows[i];
                        let (r, res) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
                        let p = ui.painter();
                        let selected = self.selection == Some(i);
                        if selected || res.hovered() {
                            p.rect_filled(r, 0., if selected { ACTIVE } else { HOVER });
                        }
                        icon(p, pos2(r.left() + 18., r.center().y), item);
                        let col = |x1: f32, x2: f32| {
                            Rect::from_min_max(r.min + vec2(x1, 0.), r.left_bottom() + vec2(x2, 0.))
                        };
                        text(
                            p,
                            col(34., columns[1] - 3.),
                            Align2::LEFT_CENTER,
                            &item.name,
                            13.,
                            TEXT,
                        );
                        text(
                            p,
                            col(columns[1] + 10., columns[2] - 2.),
                            Align2::LEFT_CENTER,
                            &item.type_label(),
                            12.5,
                            if selected { TEAL } else { MUTED },
                        );
                        if item.size != 0 {
                            text(
                                p,
                                col(columns[2], columns[3] - 10.),
                                Align2::RIGHT_CENTER,
                                &size(item.size),
                                12.5,
                                MUTED,
                            );
                        }
                        if res.double_clicked() {
                            selection = Some((i, true))
                        } else if res.clicked() {
                            selection = Some((i, false))
                        }
                        res.on_hover_text(format!(
                            "{}\n{}\n{}",
                            item.name,
                            item.type_label(),
                            item.key().map(|k| format!("{k:016x}")).unwrap_or_default()
                        ));
                    }
                });
            });
        if let Some((index, activate)) = selection {
            if activate {
                self.activate(index)
            } else {
                self.select(index)
            }
        }
    }
    pub fn draw(&mut self, ctx: &Context) {
        self.pump(ctx);
        self.keyboard(ctx);
        if self.library.is_none() {
            return self.welcome(ctx);
        }
        self.toolbar(ctx);
        TopBottomPanel::bottom("status")
            .exact_height(31.)
            .frame(frame(PANEL, 14, 0))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(count(self.rows.len(), "item"))
                            .color(TEAL)
                            .size(12.),
                    );
                    ui.add_space(8.);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let lib = self.library.as_ref().unwrap();
                        ui.label(
                            RichText::new(format!(
                                "{}    ·    {}    ·    {}",
                                count(lib.archives.len(), "archive"),
                                count(lib.stores, "store"),
                                count(lib.names, "name")
                            ))
                            .color(MUTED)
                            .size(12.),
                        );
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(&self.status)
                                        .color(if self.failed { WARN } else { MUTED })
                                        .size(12.),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&self.status);
                        });
                    });
                });
            });
        self.tree(ctx);
        self.table(ctx);
        CentralPanel::default()
            .frame(frame(BG, 0, 0))
            .show(ctx, |ui| {
                if let Some(job) = self.inspector.show(ui) {
                    self.worker.post(Action::Image(job));
                }
            });
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.draw(ctx)
    }
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl) = gl {
            self.inspector.viewport.destroy(gl)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_handles_pointer_selection_keyboard_and_filter() {
        let ctx = Context::default();
        let mut app = App::new(&ctx);
        app.library = Some(Library {
            root: PathBuf::new(),
            archives: vec![],
            names: 0,
            stores: 0,
        });
        let files = ["first/a.ini", "second/b.ini"].map(|name| Item {
            name: name.into(),
            kind: rpf9_explorer::types::Kind::File {
                path: "root.rpf".into(),
                base: 0,
                span: 512,
                index: 0,
                key: 12,
                ext: "ini".into(),
            },
            size: 17,
        });
        app.display(Listing::new(vec![], Vec::from(files)), None);
        let frame = |app: &mut App, events: Vec<Event>| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.draw(ctx),
            );
        };
        frame(&mut app, vec![]);
        let p = pos2(320., 157.);
        for pressed in [true, false] {
            frame(
                &mut app,
                vec![
                    Event::PointerMoved(p),
                    Event::PointerButton {
                        pos: p,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(app.inspector.item.as_ref().unwrap().name, "first");
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        frame(&mut app, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        assert_eq!(app.inspector.item.as_ref().unwrap().name, "second");
        frame(&mut app, vec![key(Key::F, Modifiers::CTRL)]);
        frame(&mut app, vec![Event::Text("b.ini".into())]);
        assert_eq!(app.rows.len(), 1);
        assert_eq!(app.rows[0].name, "second/b.ini");
        assert!(app.inspector.item.is_none());
    }
    #[test]
    fn texture_stores_are_not_duplicated_under_archives() {
        let mut app = App::new(&Context::default());
        app.remember(&Listing::new(vec![], vec![]));
        app.remember(&Listing::new(vec![Item::stores()], vec![]));
        assert!(app.branches[&Vec::new()].is_empty());
        assert!(app.branches.contains_key(&vec![Item::stores()]));
    }
    #[test]
    fn history_truncates_forward_only_after_successful_new_visit() {
        let mut h = History::default();
        for p in ["a", "b", "c"] {
            h.visit(&vec![Item::folder(p)], None)
        }
        h.visit(&vec![Item::folder("b")], Some(1));
        assert_eq!(h.relative(1), Some(2));
        h.visit(&vec![Item::folder("d")], None);
        assert!(h.relative(1).is_none());
        assert_eq!(h.items.len(), 3);
        assert_eq!(h.items[2][0].name, "d");
    }
}
