//! Optional, read-only baseline from the v0.1.0 viewer. Never includes fixture assets.
use anyhow::{Context, Result};
use rpf9_explorer::{
    names::Names,
    session::{Preview, Session},
    types::Item,
};
use std::{collections::HashSet, path::PathBuf, sync::Arc};

#[test]
#[ignore = "Requires a compatible local game installation"]
fn picador_and_textures() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("RPF9_GAME").context("Set RPF9_GAME")?);
    let mut session = Session::open(&root, &root, Arc::new(Names::bundled()?))?;
    let count = session.catalog.names.len();
    println!(
        "Name candidates {count}, archives {}, stores {}",
        session.catalog.archives.len(),
        session.catalog.stores.len()
    );
    let mut location = Vec::new();
    for label in ["levels.rpf", "vehicles_cars_pickup.rpf", "picador_hi.zft"] {
        let row = session
            .catalog
            .listing(&location)?
            .files
            .into_iter()
            .find(|r| r.leaf() == label)
            .context(label)?;
        location.push(row);
    }
    let Preview::Model(model) = session.preview(&location.pop().unwrap())? else {
        panic!()
    };
    let tris = model
        .meshes
        .iter()
        .map(|m| m.indices.len() / 3)
        .sum::<usize>();
    let mapped = model
        .meshes
        .iter()
        .filter_map(|m| m.diffuse)
        .collect::<HashSet<_>>();
    let mut resolved = 0;
    for t in &model.textures {
        if let Ok(data) = session.images.read(t.key, 128, 0) {
            assert_eq!(data.rgba.len(), (data.width * data.height * 4) as usize);
            resolved += 1;
        } else {
            println!("Unavailable {:016x} {:?}", t.key, t.roles)
        }
    }
    println!(
        "meshes {} tris {tris} textures {} mapped {} found {resolved} notes {:?}",
        model.meshes.len(),
        model.textures.len(),
        mapped.len(),
        model.warnings
    );
    assert_eq!(
        (
            model.meshes.len(),
            tris,
            model.textures.len(),
            mapped.len(),
            resolved
        ),
        (37, 157876, 63, 6, 62)
    );
    let stores = session.catalog.listing(&vec![Item::stores()])?;
    let store = stores
        .files
        .iter()
        .find(|e| e.leaf() == "ttdb_graphics.ttpf")
        .context("graphics")?;
    let Preview::Textures(items) = session.preview(store)? else {
        panic!()
    };
    assert_eq!(items.len(), 912);
    session.images.read(items[0].key, 128, 0)?;
    let source = root.join("textures.rpf");
    let mut single = Session::open(&root, &source, session.catalog.names.clone())?;
    let mut path = single.catalog.archives.clone();
    let group = single
        .catalog
        .listing(&path)?
        .files
        .into_iter()
        .find(|r| r.leaf() == "vehicle_common.rpf")
        .context("vehicle textures")?;
    path.push(group);
    let dict = single.catalog.listing(&path)?.files.remove(0);
    let Preview::Textures(items) = single.preview(&dict)? else {
        panic!()
    };
    assert_eq!(items[0].name, "vehicle_crumple_n");
    let a = single.images.read(items[0].key, 4096, 0)?;
    let b = single.images.read(items[0].key, 4096, 1)?;
    assert_eq!((a.width, a.height, a.layers), (512, 512, 2));
    assert_ne!(a.rgba, b.rgba);
    Ok(())
}
