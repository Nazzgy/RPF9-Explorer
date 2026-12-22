use super::*;

fn entry() -> Entry {
    Entry {
        name: 0xbad,
        hash32: None,
        ty: Some(0),
        offset: 256,
        stored: 512,
        size: 512,
        cipher: None,
        chunks: vec![],
        chunk_fmt: 0,
        digest: None,
        virt: 0,
    }
}

#[test]
fn nested_entries_use_absolute_offsets_not_display_names() {
    let path = Path::new("outer.rpf");
    let mut record = entry();
    let mount = entry_kind(path, 1024, 2048, 3, &record).unwrap();
    assert_eq!(
        mount,
        Kind::Archive {
            path: path.to_owned(),
            base: 1280,
            key: Some(0xbad)
        }
    );
    record.ty = Some(3);
    let kind = entry_kind(path, 1280, 1024, 8, &record).unwrap();
    assert_eq!(
        kind,
        Kind::File {
            path: path.to_owned(),
            base: 1280,
            span: 1024,
            index: 8,
            key: 0xbad,
            ext: "zft".into()
        }
    );
    assert_eq!(label(None, &record), "0000000000000bad.zft");
    assert_eq!(label(Some("renamed/thing"), &record), "renamed/thing.zft");
}

#[test]
fn out_of_parent_mount_and_overflow_are_rejected() {
    assert!(entry_kind(Path::new("a.rpf"), 0, 767, 0, &entry()).is_err());
    assert!(entry_kind(Path::new("a.rpf"), u64::MAX - 100, 768, 0, &entry()).is_err());
    let mut oversized = entry();
    oversized.size = MAX_RESOURCE + 1;
    assert!(!readable(&oversized));
}

#[test]
fn unnamed_and_unknown_types_remain_distinct() {
    let mut record = entry();
    record.ty = None;
    assert_eq!(label(Some("config.dat"), &record), "config.dat");
    record.ty = Some(29);
    assert_eq!(label(None, &record), "0000000000000bad.type29");
}

#[test]
fn vehicle_names_require_an_id_match() {
    let keys = HashSet::from([name64("picador/vehicleinfo")]);
    let found = vehicle_candidates(b"wrong\0xPicador\0truncated", &keys);
    assert_eq!(found, HashSet::from(["picador".to_string()]));
}

#[test]
fn discover_game_and_detached_files() {
    let tmp = std::env::temp_dir().join(format!(
        "rpf9-mount-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&tmp).unwrap();
    let root = tmp.join("game");
    let pack = root.join("pack/sub");
    fs::create_dir_all(&pack).unwrap();
    fs::write(root.join("game_test_master.exe"), b"").unwrap();
    let mut bytes = [0u8; 64];
    bytes[..4].copy_from_slice(b"9FPR");
    fs::write(pack.join("a.RPF"), bytes).unwrap();
    fs::write(root.join("b.rpf"), b"9FPR").unwrap();
    fs::write(root.join("c.rpf"), [0u8; 64]).unwrap();
    let ext = tmp.join("external.rpf");
    fs::write(&ext, bytes).unwrap();
    assert_eq!(
        find_game(&pack.join("a.RPF"), None).as_deref(),
        Some(root.as_path())
    );
    assert_eq!(
        find_game(&ext, Some(&root)).as_deref(),
        Some(root.as_path())
    );
    assert!(find_game(&ext, None).is_none());
    let (a, _) = discover(&root, None).unwrap();
    assert_eq!(a.len(), 1);
    assert_eq!(a[0].name, "pack/sub/a.RPF");
    let (a, _) = discover(&root, Some(&ext)).unwrap();
    assert_eq!(a[0].name, "external.rpf");
    assert!(discover(&root, Some(&root.join("c.rpf"))).is_err());
    fs::remove_dir_all(tmp).unwrap();
}

/// Run with RPF9_GAME pointing at an existing installation. No external
/// vocabulary is used, so discovery must work from metadata alone.
#[test]
#[ignore = "requires a compatible installation containing the stock Picador"]
fn stock_catalog() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("RPF9_GAME").context("Set RPF9_GAME")?);
    let mut catalog = Catalog::open(&root, &root, Arc::default())?;
    let mut nested = 0;
    for archive in catalog.archives.clone() {
        let listing = catalog.listing(&vec![archive.clone()])?;
        if let Some(sub) = listing.files.iter().find(|f| f.container()) {
            catalog.listing(&vec![archive, sub.clone()])?;
            nested += 1;
        }
    }
    let path = root.join("levels.rpf");
    let mut single = Catalog::open(&root, &path, Arc::default())?;
    assert_eq!(single.archives.len(), 1);
    let mut location = single.archives.clone();
    let pickup = single
        .listing(&location)?
        .files
        .into_iter()
        .find(|f| f.leaf() == "vehicles_cars_pickup.rpf")
        .context("Missing pickup archive")?;
    location.push(pickup);
    let mut item = single
        .listing(&location)?
        .files
        .into_iter()
        .find(|f| f.name == "picador_hi.zft")
        .context("Missing metadata-derived Picador name")?;
    item.name = "a different display label".into();
    let data = single.read(&item)?;
    let other = catalog.related(
        "levels.rpf",
        "levels/americas/vehicles/vehicles_cars_pickup",
        name64("picador_hi"),
        "zft",
    )?;
    assert!(data.bytes == other.bytes && data.virtual_size == other.virtual_size);
    if let Kind::File { key, .. } = &mut item.kind {
        *key ^= 1;
    }
    assert!(single.read(&item).is_err());
    let aliases = catalog.related(
        "textures.rpf",
        "",
        name64("ttdb/globalduplicates.ztdup"),
        "",
    )?;
    assert!(aliases.bytes.starts_with(b"EDUP"));
    println!(
        "{} archives, {nested} sampled children, {} stores, Picador {} bytes",
        catalog.archives.len(),
        catalog.stores.len(),
        data.bytes.len()
    );
    Ok(())
}
