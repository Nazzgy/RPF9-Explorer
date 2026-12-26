//! Synthetic, temporary loose files. No game installation or copied model data.
use rpf9_explorer::vehicle_check::check;
use std::{fs, path::PathBuf};
use vicerpf_core::hash::{joaat, name64};

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "rpf9-check-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn put(&self, suffix: &str, bytes: &[u8]) {
        fs::write(self.0.join(format!("testcar{suffix}")), bytes).unwrap();
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn set(b: &mut [u8], i: usize, bytes: &[u8]) {
    b[i..i + bytes.len()].copy_from_slice(bytes)
}
fn w(b: &mut [u8], i: usize, v: u32) {
    set(b, i, &v.to_le_bytes());
}
fn q(b: &mut [u8], i: usize, v: u64) {
    set(b, i, &v.to_le_bytes());
}
fn ptr(b: &mut [u8], i: usize, to: usize) {
    q(b, i, 0x50000000 + to as u64);
}
fn rsc(mut v: Vec<u8>, p: Vec<u8>, version: u32) -> Vec<u8> {
    v.resize(v.len().next_multiple_of(16), 0);
    let mut out = b"RSC8".to_vec();
    for x in [
        version,
        v.len() as u32 | ((version >> 4) & 15),
        p.len() as u32 | (version & 15),
    ] {
        out.extend(x.to_le_bytes());
    }
    out.extend(v);
    out.extend(p);
    out
}

fn model(stem: &str, fragment: bool) -> Vec<u8> {
    let mut v = vec![0; 4096];
    let mut p = vec![0; 512];
    let d = if fragment { 256 } else { 0 };
    if fragment {
        ptr(&mut v, 16, 480);
        ptr(&mut v, 24, d);
        ptr(&mut v, 168, 3700);
        ptr(&mut v, 480 + 24, 3700);
        set(&mut v, 3700, stem.as_bytes());
        ptr(&mut v, d + 24, 2900);
        ptr(&mut v, 2940, 3100);
        q(&mut v, 3100 - 16, 1);
        v[3008] = 1;
        ptr(&mut v, 3148, 3300);
        set(&mut v, 3300, b"chassis");
        w(&mut v, 3128, joaat("chassis"));
        set(&mut v, 3170, &[255, 255]);
    }
    ptr(&mut v, d + 168, 3800);
    set(
        &mut v,
        3800,
        format!("{stem}.#{}", if fragment { "ft" } else { "dr" }).as_bytes(),
    );
    // Shader table and a local texture dictionary.
    for (field, to) in [
        (d + 16, 2200),
        (2216, 2300),
        (2300, 2336),
        (2208, 2400),
        (2432, 2500),
        (2448, 2520),
        (2520, 2550),
        (2598, 2650),
    ] {
        ptr(&mut v, field, to);
    }
    v[2224] = 1;
    v[2456] = 1;
    w(&mut v, 2500, joaat("testcar_distant"));
    q(&mut v, 2658, name64("testcar_distant"));
    for slot in 0..3 {
        let list = 600 + slot * 400;
        ptr(&mut v, d + 80 + slot * 8, list);
        for (off, to) in [
            (0, 24),
            (24, 48),
            (56, 128),
            (128, 152),
            (216, 240),
            (240, 264),
        ] {
            ptr(&mut v, list + off, list + to);
        }
        v[list + 8] = 1;
        v[list + 102] = 1;
        ptr(&mut v, list + 160, 1824);
        q(&mut v, list + 288, 0x60000000 + 128 * (slot + 1) as u64);
        let at = 128 * (slot + 1);
        p[at] = 1;
        p[at + 4] = (3 - slot) as u8;
        p[at + 8] = 3;
        for i in 0..3 - slot {
            w(&mut p, at + 28 + i * 4, (1 << 7) | (2 << 14));
        }
        set(&mut p, at + 28 + 4 * (3 - slot), &[0, 0, 1, 0, 2, 0]);
    }
    q(&mut v, 1848, 0x60000000);
    ptr(&mut v, 1888, 1904);
    v[2112] = 12;
    w(&mut p, 12, 1f32.to_bits());
    w(&mut p, 28, 1f32.to_bits());
    rsc(v, p, if fragment { 0x1f62 } else { 0x1fb1 })
}
fn pso(regions: Vec<(u32, Vec<u8>, u32)>) -> Vec<u8> {
    let mut v = vec![0; 1024];
    set(&mut v, 16, b"0DRP");
    w(&mut v, 20, 122);
    w(&mut v, 32, 1);
    ptr(&mut v, 40, 384);
    ptr(&mut v, 56, 128);
    v[72] = regions.len() as u8;
    v[76] = regions.len() as u8;
    for (i, (kind, body, stride)) in regions.into_iter().enumerate() {
        let at = 128 + 16 * i;
        w(&mut v, at, kind);
        w(&mut v, at + 4, body.len() as u32);
        let pos = v.len();
        ptr(&mut v, at + 8, pos);
        w(&mut v, 384 + 32 * i, kind);
        w(&mut v, 408 + 32 * i, stride);
        v.extend(body);
    }
    rsc(v, vec![], 0x1f03)
}
fn small(b: &mut [u8], at: usize, block: u64, n: u32) {
    q(b, at, block);
    w(b, at + 8, n * 65537);
}
fn large(b: &mut [u8], at: usize, block: u64, n: u32) {
    w(b, at, n);
    w(b, at + 4, n);
    q(b, at + 8, block);
}
fn owner(kind: u32, mut row: Vec<u8>, mut rest: Vec<(u32, Vec<u8>, u32)>) -> Vec<u8> {
    let mut root = vec![0; 184];
    large(&mut root, 40, 2, 1);
    q(&mut row, 8, name64("testcar"));
    let size = row.len() as u32;
    let mut regions = vec![
        (0xd25ffb01, root, 184),
        (7, 3u64.to_le_bytes().to_vec(), 8),
        (kind, row, size),
    ];
    regions.append(&mut rest);
    pso(regions)
}
fn interior() -> Vec<u8> {
    let mut root = vec![0; 48];
    for at in [16, 20, 24] {
        w(&mut root, at, 1f32.to_bits());
    }
    small(&mut root, 32, 2, 1);
    let mut body = vec![0; 128];
    for i in 0..5 {
        small(&mut body, 16 + 16 * i, i as u64 + 3, 1);
    }
    pso(vec![
        (0xec238d86, root, 48),
        (0x2a27943c, body, 128),
        (0x960fa692, vec![0; 16], 16),
        (0x7a8062ac, vec![0; 4], 4),
        (0x789c82fa, vec![0; 64], 64),
        (0x33, vec![0; 16], 16),
        (0xd4d0a753, vec![0; 6], 6),
    ])
}
fn hull() -> Vec<u8> {
    let mut row = vec![0; 80];
    for i in 0..4 {
        small(&mut row, 16 + 16 * i, 4 + i as u64, 1);
    }
    let mut grid = vec![0; 40];
    w(&mut grid, 0, 1f32.to_bits());
    grid[8] = 1;
    grid[12] = 1;
    owner(
        0x9db7742e,
        row,
        vec![
            (0xa8aa3845, grid, 40),
            (0xc33a3557, vec![0; 24], 24),
            (0x14, vec![0; 4], 4),
            (0x504d1013, vec![0; 48], 48),
        ],
    )
}
fn appearance() -> Vec<u8> {
    let mut row = vec![0; 192];
    small(&mut row, 24, 4, 1);
    small(&mut row, 40, 5, 1);
    large(&mut row, 56, 9, 1);
    large(&mut row, 88, 10, 1);
    let mut colors = vec![0; 64];
    let mut surfaces = vec![0; 40];
    large(&mut colors, 0, 6, 1);
    large(&mut colors, 16, 7, 1);
    large(&mut colors, 32, 7, 1);
    large(&mut surfaces, 0, 8, 1);
    large(&mut surfaces, 16, 7, 1);
    owner(
        0xf14244fd,
        row,
        vec![
            (0x8b464cf4, colors, 64),
            (0x578f6a03, surfaces, 40),
            (0x3d9aef8b, vec![0; 12], 12),
            (0x13, vec![0; 2], 2),
            (0xf5908771, vec![0; 36], 36),
            (0xb5feb11f, vec![0; 6], 6),
            (1, vec![0; 1], 1),
        ],
    )
}
fn buckets(stride: usize, keys: &[u32]) -> Vec<u8> {
    let size = 16 + stride * 16;
    let mut table = vec![0; size * 2];
    for start in [0, size] {
        table[start..start + 16].fill(128);
    }
    for &key in keys {
        let at = size * ((key as usize >> 7) & 1);
        let slot = table[at..at + 16].iter().position(|k| *k == 128).unwrap();
        table[at + slot] = (key & 127) as u8;
        let base = at + 16 + slot * stride;
        w(&mut table, base, key);
        if stride == 464 {
            w(&mut table, base + 8, key);
            for (i, n) in [4, 4, 2, 2, 4, 4, 0, 0, 4, 4].into_iter().enumerate() {
                w(&mut table, base + 80 + i * 40, n);
            }
        }
    }
    table
}
fn handling(modes: bool, hash: u32) -> Vec<u8> {
    let keys = [
        0x64662362, 0xc6843454, 0x33cc3801, 0xa70e3a03, 0x4ff09a83, 0x535f18da,
    ];
    let mut row = vec![0; 32];
    large(&mut row, 16, 4, 2);
    w(&mut row, 20, 1);
    let mut outer = buckets(32, &[hash]);
    let offset = 528 * ((hash as usize >> 7) & 1) + 24;
    large(&mut outer, offset, 5, 2);
    w(&mut outer, offset + 4, if modes { 6 } else { 0 });
    outer[offset + 16] = u8::from(modes);
    owner(
        0xb027d799,
        row,
        vec![
            (0x101, outer, 528),
            (0x103, buckets(464, if modes { &keys } else { &[] }), 7440),
        ],
    )
}
fn package() -> Folder {
    let f = Folder::new();
    for suffix in ["_hi", "_mid", ""] {
        f.put(
            &format!("{suffix}.zft"),
            &model(&format!("testcar{suffix}"), true),
        );
    }
    for suffix in ["_batchlod", "_pickup_batchlod"] {
        f.put(
            &format!("{suffix}.zdr"),
            &model(&format!("testcar{suffix}"), false),
        );
    }
    f.put("_vehicleinfostr.zmt", &appearance());
    f.put("_hullinfo.zmt", &hull());
    f.put("_interior_bounds.zmt", &interior());
    f.put("_handlinginfo.zmt", &handling(true, joaat("testcar")));
    f
}
#[test]
fn report_and_empty_modes() -> anyhow::Result<()> {
    let f = package();
    let result = check(&f.0, "testcar")?;
    assert_eq!(result.triangles, [3, 3, 2, 3]);
    assert_eq!(result.batches, [[3, 2, 1]; 2]);
    assert_eq!(result.handling_modes, 6);
    assert!(result.diagnostics.iter().any(|d| d.contains("hub")));
    assert!(result.diagnostics.iter().any(|d| d.contains("unverified")));
    let id = joaat("testcar");
    let flag = 16 + 1024 + 184 + 8 + 32 + 528 * ((id as usize >> 7) & 1) + 24 + 16;
    let mut full = handling(true, id);
    assert_eq!(full[flag], 1);
    full[flag] = 0;
    f.put("_handlinginfo.zmt", &full);
    assert_eq!(check(&f.0, "testcar")?.handling_modes, 6);
    full[flag] = 2;
    f.put("_handlinginfo.zmt", &full);
    assert!(check(&f.0, "testcar").is_err());
    f.put("_handlinginfo.zmt", &handling(false, joaat("testcar")));
    let empty = check(&f.0, "testcar")?;
    assert_eq!(empty.handling_modes, 0);
    assert!(
        empty
            .diagnostics
            .iter()
            .any(|s| s.contains("INCOMPLETE: handlinginfo"))
    );
    Ok(())
}
#[test]
fn single_body_deformation_requires_a_bound_chain_head() {
    let f = package();
    let grid = 4608;
    let markers = grid + 0x150;
    let mut base = Vec::new();
    for suffix in ["_hi", "_mid", ""] {
        let image = model(&format!("testcar{suffix}"), true);
        let mut v = image[16..16 + 4096].to_vec();
        v.resize(5184, 0);
        ptr(&mut v, 2940, 4112);
        q(&mut v, 4096, 3);
        v[3008] = 3;
        for (i, name) in ["chassis", "hinge", "panel"].iter().enumerate() {
            let bone = 4112 + 80 * i;
            ptr(&mut v, bone + 48, 4400 + 16 * i);
            set(&mut v, 4400 + 16 * i, name.as_bytes());
            w(&mut v, bone + 28, joaat(name));
            set(&mut v, bone + 70, &(i as u16).wrapping_sub(1).to_le_bytes());
            v[bone + 72] = i as u8;
        }
        if suffix.is_empty() {
            ptr(&mut v, 160, grid);
            w(&mut v, grid, 675);
            w(&mut v, grid + 4, 3);
            ptr(&mut v, grid + 32, markers);
            w(&mut v, grid + 40, 3 * 65537);
            w(&mut v, grid + 56, 65537);
            ptr(&mut v, grid + 96, markers + 3 * 48);
            w(&mut v, grid + 104, 2 * 65537);
            // Unmarked chassis, bound hinge, panel inheriting the hinge's cell.
            for (i, (flags, parent, cell)) in
                [(0u16, u16::MAX, u16::MAX), (513, 0, 1), (512, 1, u16::MAX)]
                    .into_iter()
                    .enumerate()
            {
                let at = markers + i * 48;
                set(&mut v, at, &flags.to_le_bytes());
                set(&mut v, at + 2, &parent.to_le_bytes());
                set(&mut v, at + 8, &cell.to_le_bytes());
            }
        }
        let output = rsc(v, image[16 + 4096..].to_vec(), 0x1f62);
        f.put(&format!("{suffix}.zft"), &output);
        if suffix.is_empty() {
            base = output;
        }
    }
    check(&f.0, "testcar").unwrap();
    for (field, value) in [
        (markers + 48, 512u16), // no binding at the head
        (markers + 48 + 8, u16::MAX),
        (markers + 48 + 8, 2),
        (markers + 96 + 8, 2),
        (markers + 96 + 2, 0),
        (grid + 40, 2),
    ] {
        let mut bad = base.clone();
        set(&mut bad, 16 + field, &value.to_le_bytes());
        f.put(".zft", &bad);
        let error = check(&f.0, "testcar").expect_err(&format!("field {field}"));
        assert!(format!("{error:#}").contains("deformation"), "{error:#}");
    }
    // Multi-grid vehicles have separate binding rules.
    set(&mut base, 16 + markers + 48, &512u16.to_le_bytes());
    w(&mut base, 16 + grid + 56, 2 * 65537);
    f.put(".zft", &base);
    check(&f.0, "testcar").unwrap();
}

#[test]
fn mapped_bone_count_uses_metadata_bit_two() {
    let f = package();
    for (metadata, expected) in [(3u8, 0), (7, 1), (0x14, 1), (0x10, 0)] {
        let mut image = model("testcar", true);
        image[16 + 3100 + 66] = metadata;
        image[16 + 2900 + 118] = expected;
        f.put(".zft", &image);
        check(&f.0, "testcar").unwrap();
        image[16 + 2900 + 118] ^= 1;
        f.put(".zft", &image);
        let error = check(&f.0, "testcar").unwrap_err();
        assert!(format!("{error:#}").contains("mapped bone count"));
    }
}

#[test]
fn validate_physics_allocations_and_child_owners() {
    let f = package();
    let mut image = model("testcar", true);
    let v = &mut image[16..];
    let groups = 3336;
    let children = 3904;
    ptr(v, 32, groups);
    ptr(v, 40, children);
    v[52] = 1;
    v[54] = 2;
    q(v, groups - 8, 1);
    q(v, children - 16, 2);
    set(v, groups + 28, &[2, 0, 2, 0, 2, 0]);
    v[children + 80 + 74] = 1;
    f.put(".zft", &image);
    check(&f.0, "testcar").unwrap();

    for offset in [
        32,
        40,
        52,
        54,
        groups - 8,
        groups - 1,
        children - 16,
        children - 8,
        groups + 16,
        groups + 26,
        groups + 28,
        children + 72,
        children + 80 + 74,
    ] {
        let mut bad = image.clone();
        bad[16 + offset] ^= 1;
        f.put(".zft", &bad);
        let error = check(&f.0, "testcar").expect_err(&format!("field {offset}"));
        assert!(
            format!("{error:#}").contains("physics"),
            "{offset}: {error:#}"
        );
    }

    // Virtual addresses may not spill into the physical page.
    for (field, base, size, count) in [(32, 4072, 8, 1), (40, 4080, 16, 2)] {
        let mut bad = image.clone();
        ptr(&mut bad[16..], field, base);
        q(&mut bad[16..], base - size, count);
        f.put(".zft", &bad);
        let error = check(&f.0, "testcar").unwrap_err();
        assert!(format!("{error:#}").contains("Truncated resource"));
    }
}

#[test]
fn joint_header_cannot_alias_rotation_limits() {
    let f = package();
    let mut image = model("testcar", true);
    let v = &mut image[16..];
    ptr(v, 256 + 144, 3400);
    w(v, 3440, 1);
    w(v, 3444, 1);
    ptr(v, 3448, 3480);
    f.put(".zft", &image);
    let err = check(&f.0, "testcar").unwrap_err();
    assert!(format!("{err:#}").contains("joint header"));
    ptr(&mut image[16..], 3448, 3512);
    f.put(".zft", &image);
    check(&f.0, "testcar").unwrap();
}

#[test]
fn disallow_sharing_relocatable_texture_names() {
    let f = package();
    let mut image = model("testcar", true);
    let v = &mut image[16..];
    ptr(v, 2336 + 16, 2800);
    ptr(v, 2336 + 32, 2820);
    v[2821] = 1;
    ptr(v, 2800, 3400);
    ptr(v, 3400 + 48, 2650);
    f.put(".zft", &image);
    let error = check(&f.0, "testcar").unwrap_err();
    assert!(format!("{error:#}").contains("Shared texture"));
    // Same texture ID is valid when the slot owns its own reference.
    let v = &mut image[16..];
    ptr(v, 3400 + 48, 3536);
    q(v, 3544, name64("testcar_distant"));
    f.put(".zft", &image);
    check(&f.0, "testcar").unwrap();
}

#[test]
fn malformed_resources_are_errors() {
    let f = package();
    let bad = |suffix: &str, mut bytes: Vec<u8>, off: usize| {
        bytes[off] ^= 128;
        let path = f.0.join(format!("testcar{suffix}"));
        let original = fs::read(&path).unwrap();
        f.put(suffix, &bytes);
        let err = check(&f.0, "testcar").expect_err(&format!("{suffix} @ {off}"));
        assert!(format!("{err:#}").contains(suffix));
        f.put(suffix, &original);
    };
    bad("_hi.zft", model("testcar_hi", true), 16 + 3700);
    bad(".zft", model("testcar", true), 16 + 3128);
    bad(".zft", model("testcar", true), 16 + 3100 - 16 + 4);
    bad(".zft", model("testcar", true), 16 + 3100 - 8);
    bad("_mid.zft", model("testcar_mid", true), 16 + 256 + 88 + 3);
    bad("_batchlod.zdr", model("testcar_batchlod", false), 16 + 3800);
    bad(
        "_pickup_batchlod.zdr",
        model("testcar_pickup_batchlod", false),
        16 + 2658,
    );
    bad("_interior_bounds.zmt", interior(), 16 + 32);
    bad("_hullinfo.zmt", hull(), 16 + 1024 + 184 + 8 + 8);
    bad("_vehicleinfostr.zmt", appearance(), 16 + 1024 + 184 + 8 + 8);
    let hd = handling(true, joaat("testcar"));
    bad(
        "_handlinginfo.zmt",
        hd.clone(),
        16 + 1024 + 184 + 8 + 32 + 1056 + 16,
    );
    bad(
        "_handlinginfo.zmt",
        hd.clone(),
        16 + 1024 + 184 + 8 + 32 + 1056 + 16 + 80,
    );
    bad("_handlinginfo.zmt", hd, 16 + 56 + 7);
    f.put("_handlinginfo.zmt", &handling(true, joaat("wrong")));
    assert!(format!("{:#}", check(&f.0, "testcar").unwrap_err()).contains("JOAAT"));
    f.put("_hi.zft", b"RSC8");
    assert!(check(&f.0, "testcar").is_err());
}
#[test]
fn rejects_ambiguous_stems_and_lists_missing_files() {
    let f = Folder::new();
    for id in ["", "../car", "Test", "nul", "com2", "a/b", "a.b", "ë"] {
        assert!(
            check(&f.0, id)
                .unwrap_err()
                .to_string()
                .contains("Invalid vehicle ID")
        );
    }
    let missing = check(&f.0, "testcar").unwrap_err().to_string();
    assert!(
        missing.contains("INCOMPLETE")
            && missing.contains("testcar_mid.zft")
            && missing.contains("testcar_handlinginfo.zmt")
    );
}
