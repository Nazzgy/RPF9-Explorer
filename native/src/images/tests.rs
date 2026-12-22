use super::*;

// Same two-layer RGBA fixture as tests/test_images.py. Every layer starts
// with its own small mip, unlike the interleaved layers of a TTPF.
fn sample() -> Resource {
    let mut b = vec![0_u8; 256];
    for (pos, value) in [
        (32, 0x50000040_u64),
        (48, 0x50000048),
        (72, 0x50000050),
        (104, 0x60000000),
        (128, 0x500000d0),
    ] {
        b[pos..pos + 8].copy_from_slice(&value.to_le_bytes());
    }
    b[40] = 1;
    b[56] = 1;
    b[64] = 42;
    b[88..92].copy_from_slice(&40960u32.to_le_bytes());
    b[92] = 1;
    b[136..147].copy_from_slice(&[64, 0, 64, 0, 2, 0, 1, 28, 5, 0, 2]);
    b[216..221].copy_from_slice(b"paint");
    for (n, size) in [(1, 1024), (2, 4096), (3, 1024), (4, 4096)] {
        b.extend([n, 2, 3, 255].repeat(size));
    }
    Resource {
        bytes: b,
        virtual_size: 256,
    }
}

#[test]
fn layers_and_mips_are_independent() -> Result<()> {
    let mut images = Images::new(vec![], None);
    let links = images.dictionary(sample())?;
    assert_eq!(links[0].name, "paint");
    for (limit, value) in [(64, 2), (32, 1), (12, 1)] {
        for layer in 0..2 {
            let frame = images.read(42, limit, layer)?;
            assert_eq!(
                (frame.original_width, frame.original_height, frame.layers),
                (64, 64, 2)
            );
            assert_eq!((frame.width, frame.height), (limit, limit));
            assert_eq!(
                frame.rgba,
                [value + layer as u8 * 2, 2, 3, 255].repeat((limit * limit) as usize)
            );
        }
    }
    assert!(images.read(42, 64, 2).is_err());
    assert!(images.read(42, 0, 0).is_err());
    assert!(images.read(100, 32, 0).is_err());
    Ok(())
}

#[test]
fn malformed_resources_cannot_leak_previous_selection() -> Result<()> {
    let mut images = Images::new(vec![], None);
    let mut truncated = sample();
    truncated.bytes.pop();
    images.dictionary(truncated)?;
    assert!(images.read(42, 64, 0).is_err());
    let mut oversized = sample();
    oversized.bytes.extend([0; 4096]);
    oversized.bytes[88..92].copy_from_slice(&45056_u32.to_le_bytes());
    images.dictionary(oversized)?;
    assert!(images.read(42, 32, 1).is_err());
    images.dictionary(sample())?;
    let mut invalid = sample();
    invalid.bytes[48..56].fill(255);
    assert!(images.dictionary(invalid).is_err());
    assert!(images.read(42, 32, 0).is_err());
    Ok(())
}

#[test]
fn height_maps_and_channel_order() -> Result<()> {
    let mut images = Images::new(vec![], None);
    for (fmt, unit, expected) in [
        (56, vec![0, 128], [128, 128, 128, 255]),
        (41, 0.5_f32.to_le_bytes().to_vec(), [128, 128, 128, 255]),
        (87, vec![1, 2, 3, 4], [3, 2, 1, 4]),
        (65, vec![6], [255, 255, 255, 6]),
        (72, vec![0, 248, 0, 0, 0, 0, 0, 0], [255, 0, 0, 255]),
        // The reference rounds 3 * 255 / 31 to 25, not bit-replicated 24.
        (72, vec![3, 0, 0, 0, 0, 0, 0, 0], [0, 0, 25, 255]),
        (
            75,
            vec![0x77, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0],
            [0, 0, 16, 119],
        ),
        (
            78,
            vec![42, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0],
            [0, 0, 16, 42],
        ),
        (83, vec![128; 16], [128, 127, 255, 255]),
    ] {
        let mut r = sample();
        r.bytes.truncate(256);
        r.bytes[88..92].copy_from_slice(&4096u32.to_le_bytes());
        r.bytes[136..147].copy_from_slice(&[32, 0, 32, 0, 1, 0, 1, fmt, 5, 0, 1]);
        r.bytes.extend(unit.repeat(4096 / unit.len()));
        images.dictionary(r)?;
        let frame = images.read(42, 32, 0)?;
        assert_eq!(&frame.rgba[..4], &expected, "format {fmt}");
    }
    Ok(())
}

#[test]
fn aliases_only_apply_to_model_references() -> Result<()> {
    let mut b = vec![0; 768];
    b[..4].copy_from_slice(b"RDS5");
    b[4] = 3;
    b[8..16].copy_from_slice(&8192_u64.to_le_bytes());
    for (i, w) in [1_u64, (1 << 30) | 3, (2 << 30) | 19].iter().enumerate() {
        b[16 + i * 8..24 + i * 8].copy_from_slice(&w.to_le_bytes());
    }
    b[256..260].copy_from_slice(b"ETPF");
    b[264] = 1;
    b[268] = 4;
    b[272..276].copy_from_slice(&(31_u32 | 31 << 14 | 1 << 28).to_le_bytes());
    b[276..280].copy_from_slice(&(1_u32 << 24 | 28 << 3 | 1 << 21).to_le_bytes());
    b[280] = 1;
    b[288] = 42;
    b.extend([17, 7, 9, 255].repeat(1024));
    let path = std::env::temp_dir().join(format!(
        "rpf9-store-{}-{}.ttpf",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::io::Write::write_all(&mut std::fs::File::create_new(&path)?, &b)?;
    let mut alias = b"EDUP\x01\0\0\0".to_vec();
    alias.extend(99u64.to_le_bytes());
    alias.extend(42u64.to_le_bytes());
    let mut images = Images::new(vec![path.clone()], Some(&alias));
    assert_eq!(images.store(&path)?[0].key, 42);
    assert!(images.read(99, 64, 0).is_err());
    assert_eq!(&images.read(42, 64, 0)?.rgba[..4], &[17, 7, 9, 255]);
    images.clear();
    assert_eq!(&images.read(99, 64, 0)?.rgba[..4], &[17, 7, 9, 255]);
    images.dictionary(sample())?;
    assert_eq!(images.read(42, 64, 0)?.source, "Embedded");
    drop(images);
    std::fs::remove_file(path)?;
    Ok(())
}

#[test]
#[ignore = "requires RPF9_TEST_GAME pointing at a compatible installation"]
fn installation() -> Result<()> {
    use crate::{catalog::Catalog, names::Names};
    use vicerpf_core::hash::name64;
    let root = PathBuf::from(std::env::var("RPF9_TEST_GAME")?);
    let mut catalog = Catalog::open(&root, &root, Names::default().into())?;
    let aliases = catalog.related(
        "textures.rpf",
        "",
        name64("ttdb/globalduplicates.ztdup"),
        "",
    )?;
    let mut images = Images::new(catalog.stores.clone(), Some(&aliases.bytes));
    println!(
        "{} textures in {} stores",
        images.stores.iter().map(|s| s.index.len()).sum::<usize>(),
        images.stores.len()
    );
    for path in &catalog.stores {
        assert!(!images.store(path)?.is_empty());
    }
    images.clear();
    assert_eq!(images.palette().context("missing palette")?.len(), 8 * 256);
    let sums = |image: &ImageData| {
        std::array::from_fn::<_, 4, _>(|i| {
            image.rgba[i..]
                .iter()
                .step_by(4)
                .map(|p| u64::from(*p))
                .sum::<u64>()
        })
    };
    // Per-channel sums from the reference Python viewer on build 1.0.2.1.
    for (key, expected) in [
        (0xfbc2b8d31c2f4684, [695128, 598763, 537731, 2088960]),
        (0xbe13fa1ed9b9e90d, [262893, 240133, 232284, 4177920]),
        (0x003ab1b4158c824d, [101755, 88376, 65738, 215100]),
    ] {
        let image = images.read(key, 128, 0)?;
        assert_eq!(sums(&image), expected);
        println!(
            "{} {}x{} {} {:?}",
            image.source,
            image.width,
            image.height,
            image.format,
            sums(&image)
        );
    }
    let dict = catalog.related(
        "textures.rpf",
        "textures/vehicle_common",
        name64("vehicle_common"),
        "ztd",
    )?;
    let entries = images.dictionary(dict)?;
    let normal = entries
        .iter()
        .find(|t| t.name == "vehicle_crumple_n")
        .context("missing normal")?;
    let a = images.read(normal.key, 512, 0)?;
    let b = images.read(normal.key, 512, 1)?;
    assert_eq!((a.width, a.height, a.layers), (512, 512, 2));
    assert_ne!(a.rgba, b.rgba);
    assert_eq!(sums(&a), [33257941, 33263738, 66836625, 30508076]);
    assert_eq!(sums(&b), [33292288, 33292288, 66846720, 66846720]);
    Ok(())
}
