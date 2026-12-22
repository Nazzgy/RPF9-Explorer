//! Optional local read-only verification of the released Python viewer's workflow.
use crate::app::App;
use anyhow::{Context, Result, bail, ensure};
use eframe::egui;
use rpf9_explorer::{headless, types::Item, worker::Action};
use std::{
    fs::{self, File},
    path::Path,
    thread,
    time::{Duration, Instant},
};

fn wait(app: &mut App, ctx: &egui::Context, ready: impl Fn(&App) -> bool) -> Result<()> {
    let start = Instant::now();
    loop {
        app.pump(ctx);
        if ready(app) {
            return Ok(());
        }
        if start.elapsed() > Duration::from_secs(30) {
            bail!("Timed out: {} {}", app.status, app.inspector.message)
        }
        thread::sleep(Duration::from_millis(3));
    }
}
fn enter(app: &mut App, ctx: &egui::Context, leaf: &str) -> Result<()> {
    app.query = leaf.to_owned();
    app.rebuild();
    let i = app
        .rows
        .iter()
        .position(|row| row.leaf() == leaf)
        .with_context(|| format!("Missing {leaf}"))?;
    app.activate(i);
    wait(app, ctx, |a| !a.loading)?;
    ensure!(
        app.listing.location.last().map(Item::leaf) == Some(leaf),
        "Failed to enter {leaf}: {}",
        app.status
    );
    Ok(())
}
fn select(app: &mut App, name: &str, typ: &str) -> Result<()> {
    let index = app
        .rows
        .iter()
        .position(|item| item.leaf() == name)
        .with_context(|| format!("Missing {name}"))?;
    ensure!(
        app.rows[index].type_label() == typ,
        "Unexpected type for {name}"
    );
    app.select(index);
    app.focus_row = Some(index);
    Ok(())
}

fn fill_images(app: &mut App, ctx: &egui::Context) -> Result<()> {
    let visible = (0..app.inspector.textures.len().min(12)).collect::<Vec<_>>();
    while let Some(request) = app.inspector.request(&visible) {
        app.worker.post(Action::Image(request));
        wait(app, ctx, |a| !a.inspector.decoding())?;
    }
    ensure!(!app.inspector.thumb.is_empty(), "No thumbnails");
    Ok(())
}

fn exercise(app: &mut App, ctx: &egui::Context, root: &Path, screen: &str) -> Result<String> {
    if screen == "welcome" {
        return Ok("welcome".into());
    }
    let single = screen == "dictionary";
    app.open(if single {
        root.join("textures.rpf")
    } else {
        root.to_owned()
    });
    wait(app, ctx, |a| !a.loading)?;
    let lib = app
        .library
        .as_ref()
        .context("Failed to load installation")?;
    let info = format!(
        "archives={} stores={} names={}",
        lib.archives.len(),
        lib.stores,
        lib.names
    );
    if single {
        enter(app, ctx, "vehicle_common.rpf")?;
        select(app, "vehicle_common.ztd", ".ztd - Textures")?;
        wait(app, ctx, |a| !a.inspector.textures.is_empty())?;
        fill_images(app, ctx)?;
        let layer = app
            .inspector
            .image
            .as_ref()
            .context("Missing layer one")?
            .clone();
        ensure!(layer.layers == 2, "Expected a two-layer dictionary image");
        app.inspector.pick(0, 1);
        fill_images(app, ctx)?;
        ensure!(
            layer.rgba
                != app
                    .inspector
                    .image
                    .as_ref()
                    .context("Missing layer two")?
                    .rgba,
            "Layer selection failed"
        );
        return Ok(format!("{info} dictionary layers=2"));
    }
    if screen == "store" {
        app.browse(vec![Item::stores()], None);
        wait(app, ctx, |a| !a.loading)?;
        app.query = "ttdb_graphics.ttpf".into();
        app.rebuild();
        select(app, "ttdb_graphics.ttpf", ".ttpf - Textures")?;
        wait(app, ctx, |a| !a.inspector.textures.is_empty())?;
        fill_images(app, ctx)?;
        ensure!(app.inspector.image.is_some(), "No store image");
        return Ok(format!("{info} entries={}", app.inspector.textures.len()));
    }
    enter(app, ctx, "common.rpf")?;
    app.query = "visualsettings.dat".into();
    app.rebuild();
    select(app, "visualsettings.dat", ".dat - Config")?;
    app.go(-1);
    wait(app, ctx, |a| !a.loading)?;
    enter(app, ctx, "levels.rpf")?;
    enter(app, ctx, "vehicles_cars_pickup.rpf")?;
    app.go(-1);
    wait(app, ctx, |a| !a.loading)?;
    ensure!(app.listing.location.len() == 1, "History back failed");
    app.go(1);
    wait(app, ctx, |a| !a.loading)?;
    ensure!(app.listing.location.len() == 2, "History forward failed");
    select(app, "picador_hi.zft", ".zft - Model")?;
    wait(app, ctx, |a| a.inspector.triangles > 0)?;
    fill_images(app, ctx)?;
    let p = &mut app.inspector;
    ensure!(p.mapped > 0, "No diffuse colour maps");
    let report = format!(
        "{info} triangles={} links={} mapped={}",
        p.triangles,
        p.textures.len(),
        p.mapped
    );
    let sample = p
        .textures
        .iter()
        .position(|t| t.key == 0xbe13fa1ed9b9e90d)
        .context("No linked dashboard image")?;
    p.pick(sample, 0);
    fill_images(app, ctx)?;
    ensure!(app.inspector.image.is_some(), "Could not open texture");
    if screen == "model" {
        app.inspector.back();
    }
    Ok(report)
}

fn capture(root: &Path, target: &Path, screen: &str) -> Result<String> {
    let mut state = None;
    let mut report = Ok(String::new());
    let image = headless::render(
        |ctx| {
            if state.is_none() {
                let mut app = App::new(ctx);
                report = exercise(&mut app, ctx, root, screen);
                state = Some(app);
            }
            if report.is_ok() {
                state.as_mut().unwrap().draw(ctx)
            }
        },
        1460,
        900,
    )?;
    let report = report?;
    if let Some(e) = state.unwrap().inspector.viewport.error() {
        bail!("OpenGL: {e}")
    }
    let mut encoder = png::Encoder::new(
        File::create_new(target.join(format!("{screen}.png")))?,
        image.width() as u32,
        image.height() as u32,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(bytemuck::cast_slice(&image.pixels))?;
    writer.finish()?;
    Ok(format!("{screen}: {report}"))
}

pub fn run(root: &Path, out: &Path) -> Result<()> {
    let root = root.canonicalize()?;
    let target = std::path::absolute(out)?;
    let parent = target.parent().context("Missing parent")?.canonicalize()?;
    ensure!(
        root.is_dir() && !parent.starts_with(&root),
        "Select a new folder outside the game"
    );
    fs::create_dir(&target)?;
    let mut report = String::new();
    for screen in ["welcome", "model", "link", "dictionary", "store"] {
        match capture(&root, &target, screen) {
            Ok(line) => report += &format!("{line}\n"),
            Err(e) => {
                fs::write(target.join("error.txt"), format!("{report}{screen}: {e:#}"))?;
                return Err(e);
            }
        }
    }
    fs::write(target.join("result.txt"), report)?;
    Ok(())
}
