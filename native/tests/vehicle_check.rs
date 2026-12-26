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

fn solver_fixture(f: &Folder) -> Vec<u8> {
    let image = model("testcar", true);
    let mut v = image[16..16 + 4096].to_vec();
    let grid = 4096;
    let markers = grid + 336;
    let root = 4800;
    let points = 5168;
    let cell = points + 8 * 16;
    let hinge = cell + 48;
    let map = 5408;
    let packed = map + 208;
    let joints = packed + 11 * 16;
    let regions = joints + 32;
    v.resize(regions + 16, 0);
    let rig = |data: &mut [u8]| {
        w(data, 256 + 200, 1);
        ptr(data, 256 + 232, 3650);
        set(data, 3650, b"skel\0");
        w(data, 256 + 256, 0x12340001);
        q(data, 3100 - 16, 4);
        data[3008] = 4;
        for (i, name) in ["chassis", "shell", "hinge", "panel"].iter().enumerate() {
            let bone = 3100 + 80 * i;
            ptr(data, bone + 48, 3456 + 16 * i);
            set(data, 3456 + 16 * i, name.as_bytes());
            w(data, bone + 28, joaat(name));
            set(data, bone + 70, &[u16::MAX, 0, 0, 2][i].to_le_bytes());
            data[bone + 72] = i as u8;
        }
    };
    rig(&mut v);
    for suffix in ["_hi", "_mid"] {
        let mut other = model(&format!("testcar{suffix}"), true);
        rig(&mut other[16..]);
        f.put(&format!("{suffix}.zft"), &other);
    }
    ptr(&mut v, 160, grid);
    w(&mut v, grid, 675);
    w(&mut v, grid + 4, 4);
    w(&mut v, grid + 8, 1);
    w(&mut v, grid + 12, 1);
    w(&mut v, grid + 20, 0x9876abcd);
    let region_desc = markers + 320;
    for (i, value) in [7u16, 3, 8, 0, 1, 0, 0, 65535, 0, 65535, 65535]
        .into_iter()
        .enumerate()
    {
        set(&mut v, region_desc + 2 * i, &value.to_le_bytes());
    }
    ptr(&mut v, 232, map);
    w(&mut v, map, 1001);
    w(&mut v, map + 4, 0x1234abcd);
    for (field, to, count) in [
        (grid + 32, markers, 4),
        (grid + 48, region_desc, 1),
        (grid + 64, markers + 192, 8),
        (grid + 96, markers + 288, 1),
        (grid + 240, root, 1),
        (root, points, 8),
        (root + 80, cell, 1),
        (root + 128, hinge, 1),
        (map + 16, packed, 11),
        (map + 32, joints, 4),
        (map + 48, regions, 1),
    ] {
        ptr(&mut v, field, to);
        w(&mut v, field + 8, count * 65537);
    }
    let none = u16::MAX;
    for (i, (pose, row)) in [
        ([0, none, none, 0, none], [0, 0, 0, none]),
        ([1, 0, 0, none, 0], [0, 0, none, 0]),
        ([513, 0, 0, none, 0], [none, none, none, 0]),
        ([512, 2, none, none, none], [none, none, none, 2]),
    ]
    .into_iter()
    .enumerate()
    {
        for (j, value) in pose.into_iter().enumerate() {
            set(&mut v, markers + 48 * i + 2 * j, &value.to_le_bytes());
        }
        for (j, value) in row.into_iter().enumerate() {
            set(&mut v, joints + 8 * i + 2 * j, &value.to_le_bytes());
        }
    }
    set(&mut v, regions, &[0, 0, 255, 255, 1, 0, 0, 0]);
    for (i, value) in [4, 1, 8, 1, 2, 10, u32::MAX, u32::MAX]
        .into_iter()
        .enumerate()
    {
        w(&mut v, packed + 4 * i, value);
    }
    for i in 0..8 {
        for axis in 0..3 {
            let value = ((i >> axis) & 1) as f32;
            w(&mut v, points + 16 * i + 4 * axis, value.to_bits());
            w(&mut v, markers + 192 + 12 * i + 4 * axis, value.to_bits());
            w(&mut v, packed + 32 + 16 * i + 4 * axis, value.to_bits());
        }
        w(
            &mut v,
            packed + 32 + 16 * i + 12,
            ((i & 1) as f32).to_bits(),
        );
        w(&mut v, points + 16 * i + 12, 1f32.to_bits());
        v[markers + 288 + 2 * i] = i as u8;
        v[packed + 160 + 2 * i] = i as u8;
        v[cell + 2 * i] = i as u8;
        if i < 6 {
            v[hinge + 2 * i] = i as u8;
        }
    }
    v[root + 251] = 1;
    w(&mut v, root + 280, 8f32.to_bits());
    w(&mut v, cell + 16, 1f32.to_bits());
    v
}

#[test]
fn single_body_render_map_matches_grid_and_other_lods() {
    let f = package();
    let v = solver_fixture(&f);
    let map = 5408;
    let packed = map + 208;
    let joints = packed + 176;
    let regions = joints + 32;
    let image = rsc(v, model("testcar", true)[16 + 4096..].to_vec(), 0x1f62);
    f.put(".zft", &image);
    check(&f.0, "testcar").unwrap();
    for field in [
        232,
        256 + 200,
        256 + 232,
        3650,
        512,
        512 + 2,
        4096 + 336 + 48 + 4,  // shell owner
        4096 + 336 + 320 + 8, // physics region cell count
        map,
        map + 4,
        map + 6,
        map + 24,
        map + 42,
        map + 56,
        map + 207,
        packed,
        packed + 24,
        packed + 32,
        packed + 44,
        packed + 160,
        joints,
        joints + 8,
        joints + 16,
        joints + 26,
        joints + 30,
        regions + 2,
        regions + 4,
        regions + 6,
    ] {
        let mut bad = image.clone();
        bad[16 + field] ^= 1;
        f.put(".zft", &bad);
        let err = check(&f.0, "testcar").expect_err(&format!("map field {field}"));
        assert!(
            format!("{err:#}").contains("render map"),
            "{field}: {err:#}"
        );
    }
    f.put(".zft", &image);
    for suffix in ["_hi.zft", "_mid.zft"] {
        let original = fs::read(f.0.join(format!("testcar{suffix}"))).unwrap();
        for field in [232, 256 + 200, 256 + 232, 3650, 512, 512 + 2] {
            let mut bad = original.clone();
            bad[16 + field] ^= 1;
            f.put(suffix, &bad);
            assert!(check(&f.0, "testcar").is_err());
        }
        let mut truncated = original.clone();
        ptr(&mut truncated[16..], 256 + 232, 4094);
        set(&mut truncated[16..], 4094, b"skel\0");
        f.put(suffix, &truncated);
        assert!(check(&f.0, "testcar").is_err());
        f.put(suffix, &original);
    }
}

// Same one-cell solver as solver_fixture. Each passive panel adds two
// copies of its sheet, with global corners and anchors in the root cell.
fn panel_fixture(f: &Folder, panels: usize) -> Vec<u8> {
    let mut v = solver_fixture(f);
    let count = 1 + 2 * panels;
    // The bonnet has a dedicated mesh child. The boot uses its pivot directly.
    let nb = 3 + panels;
    let rig = |v: &mut [u8]| {
        v[3008] = nb as u8;
        for (i, name) in ["chassis", "shell", "bonnet", "bonnet_mesh", "boot"][..nb]
            .iter()
            .enumerate()
        {
            let at = 6000 + i * 80;
            ptr(v, at + 48, 6500 + 16 * i);
            set(v, 6500 + 16 * i, name.as_bytes());
            w(v, at + 28, joaat(name));
            set(v, at + 70, &[u16::MAX, 0, 0, 2, 0][i].to_le_bytes());
            v[at + 72] = i as u8;
        }
        ptr(v, 2940, 6000);
        q(v, 6000 - 16, nb as u64);
    };
    let physical = model("testcar", true)[16 + 4096..].to_vec();
    for suffix in ["_hi", "_mid"] {
        let image = fs::read(f.0.join(format!("testcar{suffix}.zft"))).unwrap();
        let mut other = image[16..16 + 4096].to_vec();
        other.resize(6608, 0);
        rig(&mut other);
        f.put(
            &format!("{suffix}.zft"),
            &rsc(other, physical.clone(), 0x1f62),
        );
    }
    v.resize(10000, 0);
    rig(&mut v);
    let grid = 4096;
    let map = 5408;
    for (field, to, n) in [
        (grid + 32, 6608, nb),
        (grid + 48, 6912, count),
        (grid + 64, 7040, 8 * count),
        (grid + 80, 7520, count),
        (grid + 96, 7536, count),
        (grid + 112, 7696, 8 * (count - 1)),
        (grid + 224, 9456, 1),
        (grid + 296, 7952, count),
        (map + 16, 8560, 2 + 9 * count),
        (map + 32, 9360, nb),
        (map + 48, 9408, count),
    ] {
        ptr(&mut v, field, to);
        w(&mut v, field + 8, n as u32 * 65537);
    }
    for (i, value) in [nb, count, 1 + panels, panels].into_iter().enumerate() {
        w(&mut v, grid + 4 + 4 * i, value as u32);
    }
    for (i, value) in [
        nb,
        count,
        8 * count,
        count,
        2,
        2 + 8 * count,
        u32::MAX as usize,
        u32::MAX as usize,
    ]
    .into_iter()
    .enumerate()
    {
        w(&mut v, 8560 + 4 * i, value as u32);
    }
    let none = u16::MAX;
    let row = |v: &mut [u8], at: usize, values: &[u16]| {
        for (i, value) in values.iter().enumerate() {
            set(v, at + 2 * i, &value.to_le_bytes());
        }
    };
    for i in 0..count {
        let k = i as u16;
        let (flags, bone, pair) = if i == 0 {
            (7, 0, none)
        } else if i <= panels {
            (40, 2 * k, k + panels as u16)
        } else {
            (49, 2 * (k - panels as u16), k - panels as u16)
        };
        row(
            &mut v,
            6912 + 22 * i,
            &[
                flags,
                if i == 0 { 3 } else { 2 },
                8,
                8 * k,
                1,
                k,
                bone,
                if i == 0 { none } else { 0 },
                if i == 0 { 0 } else { none },
                none,
                pair,
            ],
        );
        row(&mut v, 9408 + 8 * i, &[(flags >> 3) & 1, pair, 1, k]);
        if i != 0 {
            row(&mut v, 7520 + 2 * i, &[none]);
        }
        for j in 0..8 {
            let n = 8 * i + j;
            v.copy_within(4624 + 12 * j..4624 + 12 * j + 12, 7040 + 12 * n);
            v.copy_within(5648 + 16 * j..5648 + 16 * j + 16, 8592 + 16 * n);
            v[7536 + 32 * i + 2 * j] = n as u8;
            v[8592 + 128 * count + 16 * i + 2 * j] = n as u8;
        }
    }
    v.copy_within(4432..4528, 6608);
    v.copy_within(5792..5808, 9360);
    for i in 1..=panels {
        let pivot = 2 * i;
        let m = (i + panels) as u16;
        row(&mut v, 6608 + 48 * pivot, &[1031, 0, 0, i as u16, 0]);
        row(&mut v, 9360 + 8 * pivot, &[m, m, i as u16, 0]);
        if pivot + 1 == nb {
            continue;
        }
        row(
            &mut v,
            6608 + 48 * (pivot + 1),
            &[3, pivot as u16, m, none, m],
        );
        row(&mut v, 9360 + 8 * (pivot + 1), &[m, m, none, pivot as u16]);
    }
    rsc(v, physical, 0x1f62)
}

#[test]
fn paired_hinges_use_the_root_solver_and_matching_render_cells() {
    let f = package();
    for panels in [1, 2] {
        let base = panel_fixture(&f, panels);
        f.put(".zft", &base);
        check(&f.0, "testcar").unwrap();
        for field in [
            4096 + 8,
            4096 + 12,
            4096 + 16,
            4096 + 56,
            4096 + 58,
            4096 + 120,
            4096 + 232,
            4096 + 304,
            6912 + 22,
            6912 + 42,
            6912 + 34,
            6616 + 96,
            6608 + 144 + 4,
            6608 + 144 + 8,
            7040 + 96,
            7520,
            7522,
            7536 + 32,
            7696,
            7698,
            8564,
            9360 + 16,
            9360 + 26,
            9408 + 8,
            9408 + 10,
            9408 + 14,
            4800 + 8,
        ] {
            let mut bad = base.clone();
            bad[16 + field] ^= 1;
            f.put(".zft", &bad);
            let error =
                check(&f.0, "testcar").expect_err(&format!("panels={panels},field={field}"));
            assert!(format!("{error:#}").contains("deformation"), "{error:#}");
        }
    }
}

#[test]
fn single_body_solver_checks_hinges_and_record_bounds() {
    let f = package();
    let image = model("testcar", true);
    let mut v = solver_fixture(&f);
    let grid = 4096;
    let root = 4800;
    let points = 5168;
    let cell = points + 8 * 16;
    let hinge = cell + 48;
    let inspect = |v: &[u8]| {
        f.put(
            ".zft",
            &rsc(v.to_vec(), image[16 + 4096..].to_vec(), 0x1f62),
        );
        check(&f.0, "testcar")
    };
    inspect(&v).unwrap();
    for (field, value, reason) in [
        (root + 251, 0, "hinge flag"),
        (root + 251, 2, "hinge flag"),
        (grid + 248, 2, "root"),
        (grid + 72, 7, "point"),
        (grid + 104, 2, "cell"),
        (root + 10, 7, "point"),
        (root + 90, 2, "cell"),
        (root + 138, 2, "hinge"),
        (cell + 14, 8, "corner"),
        (hinge + 10, 8, "hinge"),
    ] {
        let mut bad = v.clone();
        bad[field] = value;
        let err = inspect(&bad).expect_err(reason);
        assert!(format!("{err:#}").contains(reason), "{field}: {err:#}");
    }
    for field in [points + 124, cell + 40, hinge + 36, root + 280] {
        let mut bad = v.clone();
        w(&mut bad, field, f32::NAN.to_bits());
        assert!(inspect(&bad).is_err(), "non-finite field {field}");
    }
    for field in [grid + 240, root, root + 80, root + 128] {
        let mut bad = v.clone();
        ptr(&mut bad, field, v.len() - 16);
        assert!(inspect(&bad).is_err(), "truncated array at {field}");
    }
    // Absent hinges require a clear flag. Multi-grid templates are out of scope.
    v[root + 128..root + 144].fill(0);
    assert!(inspect(&v).is_err());
    v[root + 251] = 0;
    inspect(&v).unwrap();
    v[root + 251] = 1;
    w(&mut v, grid + 56, 2 * 65537);
    inspect(&v).unwrap();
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

// Glass on a synthetic single-joint fragment. The table offsets are relative
// to HWGV, while row starts are relative to the end of the row directory.
fn pane_fixture(width: u16, height: u16, pixels: &[u8]) -> Vec<u8> {
    let source = model("testcar", true);
    let mut v = source[16..4112].to_vec();
    let mut physical = source[4112..].to_vec();
    let table = 5120;
    let pane = table + 32;
    let size = (32 + 112 + pixels.len()).next_multiple_of(16);
    v.resize(table + size, 0);
    ptr(&mut v, 32, 3336);
    ptr(&mut v, 40, 3904);
    w(&mut v, 52, 65537);
    q(&mut v, 3328, 1);
    q(&mut v, 3888, 1);
    set(&mut v, 3336 + 28, &[1, 0, 1, 0, 1, 0]);
    ptr(&mut v, 3904 + 48, 4096);
    v[4096 + 16] = 3;
    w(&mut v, 4096 + 76, 0x8400364f);
    w(&mut v, 2336, joaat("standard_vehicle_glass"));
    ptr(&mut v, 648 + 32, 4240);
    ptr(&mut v, 648 + 40, 4256);
    v[4256] = 1;
    v[648 + 16] = 1;
    ptr(&mut v, 1824 + 64, 4400);
    v[4400 + 208] = 12;
    v[4400 + 228] = 2;
    v[4400 + 280] = 57;
    w(&mut v, 4400 + 80, 48);
    q(&mut v, 4400 + 312, 3 << 10);
    w(&mut v, 1824 + 8, 16);
    v[1824 + 12] = 4;
    physical[48..54].fill(0);
    ptr(&mut v, 240, table);
    set(&mut v, table, b"HWGV");
    w(&mut v, table + 4, 112 | (1 << 16));
    w(&mut v, table + 8, size as u32);
    w(&mut v, table + 16, 32);
    set(&mut v, pane + 64, b"CWGV");
    w(
        &mut v,
        pane + 72,
        u32::from(width) | (u32::from(height) << 16),
    );
    w(&mut v, pane + 76, pixels.len() as u32);
    w(&mut v, pane + 96, 0x20000);
    set(&mut v, pane + 112, pixels);
    rsc(v, physical, 0x1f62)
}

#[test]
fn shatter_map_links_and_nonfatal_missing_glass() {
    let f = package();
    let inspect = |image: &[u8]| {
        f.put(".zft", image);
        check(&f.0, "testcar")
    };
    let img = pane_fixture(
        7,
        2,
        &[0, 0, 6, 0, 1, 3, 12, 255, 37, 255, 0, 1, 1, 2, 5, 5, 4],
    );
    let report = inspect(&img).unwrap();
    assert_eq!(report.shatter_maps["testcar.zft"], 1);
    assert_eq!(report.shatter_maps["testcar_mid.zft"], 0);
    let mut missing = img.clone();
    q(&mut missing, 16 + 240, 0);
    w(&mut missing, 16 + 4096 + 76, 0x364f);
    let report = inspect(&missing).unwrap();
    assert_eq!(report.shatter_maps["testcar.zft"], 0);
    assert!(report.diagnostics.iter().any(|d| d.contains("testcar.zft")
        && d.contains("shatter")
        && !d.starts_with("INCOMPLETE")));
    let table = 5120;
    let pane = table + 32;
    for offset in [
        table,
        table + 4,
        table + 12,
        table + 16,
        table + 24,
        table + 175,
        pane + 64,
        pane + 68,
        pane + 70,
        pane + 98,
        pane + 112,
        pane + 114,
        2336,
        4240,
        4256,
        648 + 16,
        4400 + 228,
        img.len() - 512 - 16 + 48,
    ] {
        let mut bad = img.clone();
        bad[16 + offset] ^= 1;
        let err = inspect(&bad).expect_err(&format!("field {offset}"));
        assert!(format!("{err:#}").contains("shatter"), "{offset}: {err:#}");
    }
    for field in [table + 8, table + 16, pane + 76, 4400 + 80] {
        let mut bad = img.clone();
        w(&mut bad, 16 + field, u32::MAX);
        assert!(inspect(&bad).is_err());
    }
}

#[test]
fn panes_can_share_geometry_and_use_a_different_shader_ordinal() {
    let f = package();
    let source = pane_fixture(1, 1, &[]);
    let mut v = source[16..source.len() - 512].to_vec();
    let physical = source[source.len() - 512..].to_vec();
    let inspect = |v: &[u8]| {
        f.put(".zft", &rsc(v.to_vec(), physical.clone(), 0x1f62));
        check(&f.0, "testcar")
    };
    // Both records refer to geometry 0. Only material 1 is window glass.
    v[2224] = 2;
    ptr(&mut v, 2308, 4752);
    w(&mut v, 2336, 0);
    w(&mut v, 4752, joaat("standard_vehicle_glass"));
    v[4240] = 1;
    v[54] = 2;
    q(&mut v, 3888, 2);
    set(&mut v, 3336 + 28, &[2, 0, 2, 0, 2, 0]);
    ptr(&mut v, 3904 + 80 + 48, 4880);
    v[3904 + 80 + 74] = 1;
    v[4880 + 16] = 3;
    w(&mut v, 4880 + 76, 0x8400364f);
    v.extend_from_within(5152..5264);
    v[5120 + 6] = 2;
    w(&mut v, 5120 + 8, 256);
    w(&mut v, 5120 + 20, 1);
    w(&mut v, 5120 + 24, 144);
    v[5264 + 68] = 1;
    assert_eq!(inspect(&v).unwrap().shatter_maps["testcar.zft"], 2);
    for (field, value) in [
        (5120 + 24, 128),
        (5120 + 24, 145),
        (5120 + 8, 255),
        (5120 + 20, 2),
    ] {
        let mut bad = v.clone();
        w(&mut bad, field, value);
        assert!(inspect(&bad).is_err());
    }
    v[5120 + 20] = 0;
    v[5264 + 68] = 0;
    assert!(inspect(&v).is_err());
}

#[test]
fn shatter_runs_are_bounded_by_each_row() {
    let f = package();
    let inspect = |width, height, samples: &[u8]| {
        f.put(".zft", &pane_fixture(width, height, samples));
        check(&f.0, "testcar")
    };
    inspect(1, 1, &[]).unwrap();
    inspect(3, 1, &[0, 0, 0, 0, 255, 2, 2, 255]).unwrap();
    inspect(4, 1, &[0, 0, 0, 3, 255, 255, 255, 255, 255]).unwrap();
    let mut placeholder = pane_fixture(74, 2, &[0, 0, 1, 0, 255, 255]);
    w(&mut placeholder, 16 + 5152 + 96, 0x10020001);
    f.put(".zft", &placeholder);
    check(&f.0, "testcar").unwrap();
    for row in [
        &[][..],
        &[0, 0, 255],
        &[0, 0, 2, 0, 0, 255],
        &[0, 0, 0, 4, 0, 0, 0, 0, 0, 255],
        &[0, 0, 0, 0, 1],
        &[0, 0, 0, 0, 1, 255, 0],
        &[0, 0, 0, 0, 1, 2],
        &[0, 0, 0, 0, 1, 1, 1, 4],
        &[0, 0, 0, 0, 1, 2, 3, 4],
        &[0, 0, 0, 0, 1, 2, 4, 4, 4, 4],
    ] {
        assert!(inspect(4, 1, row).is_err(), "{row:?}");
    }
    assert!(inspect(4, 2, &[0, 0, 0, 0, 0, 0, 1, 255]).is_err());
    assert!(inspect(0, 1, &[0, 0, 0, 0, 1, 255]).is_err());
}

// A closed cuboid made of six split quads. Build edge links by matching
// reversed oriented edges, independently from the exporter's chosen indexing.
fn triangle_pane() -> Vec<u8> {
    let source = pane_fixture(1, 1, &[]);
    let mut v = source[16..source.len() - 512].to_vec();
    v.resize(6400, 0);
    let b = 5360;
    ptr(&mut v, 3904 + 48, b);
    v[b + 16] = 4;
    v[b + 17] = 0x43;
    for (field, pos) in [
        (120, 5680),
        (136, 5776),
        (176, 5728),
        (192, 5968),
        (200, 6000),
        (240, 6096),
        (264, 6112),
        (280, 6160),
    ] {
        ptr(&mut v, b + field, pos);
    }
    for field in [132, 208] {
        w(&mut v, b + field, 8);
    }
    w(&mut v, b + 212, 12);
    v[b + 288] = 1;
    w(&mut v, 6096, 0x8400364f);
    w(&mut v, 6112 + 16, 8);
    w(&mut v, 6112 + 20, 8);
    ptr(&mut v, 6112 + 24, 6144);
    for i in 0..8 {
        for k in 0..3 {
            let sign: i16 = if i & (1 << k) == 0 { -1 } else { 1 };
            set(&mut v, 5680 + 6 * i + 2 * k, &(sign * 980).to_le_bytes());
            set(&mut v, 5728 + 6 * i + 2 * k, &(sign * 1000).to_le_bytes());
        }
        w(&mut v, 5968 + 4 * i, 1);
        ptr(&mut v, 6000 + 8 * i, 6064 + 4 * i);
        w(&mut v, 6064 + 4 * i, i as u32);
    }
    let mut edges = std::collections::BTreeMap::new();
    for (face, [a, b, c, d]) in [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ]
    .into_iter()
    .enumerate()
    {
        for (split, tri) in [[a, b, c], [a, c, d]].into_iter().enumerate() {
            let i = 2 * face + split;
            let at = 5776 + 16 * i;
            for k in 0..3 {
                let (from, to) = (tri[k], tri[(k + 1) % 3]);
                v[at + 4 + 2 * k] = from as u8;
                v[6144 + 2 * from] = i as u8;
                edges.insert((from, to), (i, at + 10 + 2 * k));
            }
        }
    }
    for (&(a, b), &(_, pos)) in &edges {
        v[pos] = edges[&(b, a)].0 as u8;
    }
    rsc(v, source[source.len() - 512..].to_vec(), 0x1f62)
}

#[test]
fn triangle_glass_uses_face_materials_and_reciprocal_edges() {
    let f = package();
    let inspect = |image: &[u8]| {
        f.put(".zft", image);
        check(&f.0, "testcar")
    };
    let img = triangle_pane();
    let report = inspect(&img).unwrap();
    let materials = &report.collision_materials["testcar.zft"];
    assert_eq!(materials.triangles, [(0x8400364f, 12)].into());
    assert!(materials.boxes.is_empty() && materials.discs.is_empty());
    let mut no_aux = img.clone();
    q(&mut no_aux, 16 + 5360 + 264, 0);
    inspect(&no_aux).unwrap();
    // A native sheet may use a different vertex count, face count or
    // flags. Do not interpret its material or adjacency as a closed cuboid.
    for (field, value) in [(17, 1), (208, 4), (212, 2)] {
        let mut sheet = img.clone();
        sheet[16 + 5360 + field] = value;
        sheet[16 + 5776 + 10] = 255;
        assert!(inspect(&sheet).unwrap().collision_materials.is_empty());
    }
    for (field, value) in [
        (5360 + 132, 7),
        (5776 + 3, 1),
        (5776 + 4, 8),
        (5776 + 6, 0),
        (5776 + 10, 12),
        (5776 + 10, 0),
        (5776 + 10, 11),
        (5968, 9),
        (6064, 8),
        (6112 + 16, 7),
        (6144, 12),
        (6160, 1),
        (5360 + 288, 0),
        (6096 + 3, 0),
        (6096, 0),
    ] {
        let mut bad = img.clone();
        bad[16 + field] = value;
        assert!(inspect(&bad).is_err(), "field {field}");
    }
    for field in [
        5360 + 120,
        5360 + 136,
        5360 + 176,
        5360 + 192,
        5360 + 200,
        5360 + 240,
        5360 + 264,
        5360 + 280,
        6000,
        6112 + 24,
    ] {
        let mut bad = img.clone();
        ptr(&mut bad[16..], field, 6399);
        assert!(inspect(&bad).is_err(), "pointer {field}");
    }
    let mut mixed = img.clone();
    q(&mut mixed, 16 + 240, 0);
    mixed[16 + 5360 + 288] = 2;
    w(&mut mixed, 16 + 6104, 0x3056);
    mixed[16 + 6160] = 1;
    assert_eq!(
        inspect(&mixed).unwrap().collision_materials["testcar.zft"].triangles,
        [(0x8400364f, 11), (0x3056, 1)].into()
    );
}

#[test]
fn collision_materials_are_counted_per_fragment_and_primitive() {
    let f = package();
    let image = model("testcar", true);
    let physical = image[16 + 4096..].to_vec();
    let mut v = image[16..16 + 4096].to_vec();
    v.resize(5120, 0);
    let groups = 3336;
    let children = 3904;
    ptr(&mut v, 32, groups);
    ptr(&mut v, 40, children);
    v[52] = 1;
    v[54] = 5;
    q(&mut v, groups - 8, 1);
    q(&mut v, children - 16, 5);
    set(&mut v, groups + 28, &[5, 0, 5, 0, 5, 0]);
    // Two boxes, one disc, an unsupported geometry bound and an absent bound.
    for (i, kind) in [3, 3, 8, 4, 0].into_iter().enumerate() {
        let child = children + i * 80;
        v[child + 74] = i as u8;
        if kind != 0 {
            let bound = 4352 + 128 * i;
            ptr(&mut v, child + 48, bound);
            v[bound + 16] = kind;
            w(
                &mut v,
                bound + 76,
                if kind == 3 { 0xabcd0000 } else { 0x317b },
            );
        }
    }
    let inspect = |v: &[u8]| {
        f.put(".zft", &rsc(v.to_vec(), physical.clone(), 0x1f62));
        check(&f.0, "testcar")
    };
    let warning = |s: &String| {
        s.contains("testcar.zft") && s.contains("0x0000") && !s.starts_with("INCOMPLETE")
    };
    let initial = inspect(&v).unwrap();
    assert!(initial.diagnostics.iter().any(warning));
    let counts = &initial.collision_materials["testcar.zft"];
    assert_eq!(counts.boxes, [(0, 2)].into());
    assert_eq!(counts.discs, [(0x317b, 1)].into());
    assert_eq!(initial.collision_materials.len(), 1);
    w(&mut v, 4352 + 76, 0xffaa0123);
    let mixed = inspect(&v).unwrap();
    assert_eq!(
        mixed.collision_materials["testcar.zft"].boxes,
        [(0, 1), (0x123, 1)].into()
    );
    assert!(!mixed.diagnostics.iter().any(warning));
    // Unknown shapes do not require a primitive material word.
    ptr(&mut v, children + 3 * 80 + 48, 5088);
    v[5088 + 16] = 4;
    inspect(&v).unwrap();
    v[5088 + 16] = 3;
    assert!(inspect(&v).is_err());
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
