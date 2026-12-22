use super::*;

struct Empty;
impl ModelContext for Empty {
    fn read(&mut self, _: &str, _: &str, _: u64, _: &str) -> Result<Resource> {
        bail!("no archive")
    }
    fn palette(&mut self) -> Option<Vec<[u8; 3]>> {
        None
    }
    fn name(&self, _: u64) -> Option<String> {
        None
    }
}

fn put<const N: usize>(data: &mut [u8], at: usize, value: [u8; N]) {
    data[at..at + N].copy_from_slice(&value);
}

// One drawable, one material and one meshlet with three vertices.
fn fixture() -> Resource {
    let mut b = vec![0u8; 2304];
    for (p, to) in [
        (80, 128),
        (128, 160),
        (160, 192),
        (200, 256),
        (256, 320),
        (328, 432),
        (384, 544),
        (544, 576),
        (496, 640),
        (16, 1000),
        (1016, 1056),
        (1056, 1104),
        (1120, 1200),
        (1136, 1232),
        (1200, 1280),
        (1328, 1408),
    ] {
        put(&mut b, p, (0x50000000u64 + to).to_le_bytes());
    }
    for p in [136, 246, 1024] {
        b[p] = 1;
    }
    put(&mut b, 456, 0x60000000u64.to_le_bytes());
    put(&mut b, 600, 0x60000080u64.to_le_bytes());
    b[848] = 12;
    b[876] = 4;
    b[752] = 36;
    b[1233] = 1;
    put(&mut b, 1240, DIFFUSE.to_le_bytes());
    put(&mut b, 1416, 12345u64.to_le_bytes());
    put(&mut b, 2060, 1.0f32.to_le_bytes());
    put(&mut b, 2076, 1.0f32.to_le_bytes());
    put(&mut b, 2084, (-4096i16).to_le_bytes());
    put(&mut b, 2086, 2048i16.to_le_bytes());
    b[2176] = 1;
    b[2180] = 1;
    b[2184] = 3;
    put(&mut b, 2204, ((1u32 << 7) | (2 << 14)).to_le_bytes());
    b[2210] = 1;
    b[2212] = 2;
    Resource {
        bytes: b,
        virtual_size: 2048,
    }
}

#[test]
fn meshlet_uv_generated_normal_and_unresolved_link() {
    let result = decode(&fixture(), "example.zdd", &mut Empty).unwrap();
    let m = &result.meshes[0];
    assert_eq!(m.indices, [0, 1, 2]);
    assert_eq!(m.vertices[0].uv, [-0.5, 0.75]);
    assert_eq!(m.vertices[1].normal, [0., 0., 1.]);
    assert_eq!(m.diffuse, Some(12345));
    assert_eq!(result.textures.len(), 1);
    assert_eq!(result.textures[0].roles, ["Diffuse"]);
}

#[test]
fn packed_vehicle_surface_is_not_an_rgb_texture() {
    let mut r = fixture();
    put(&mut r.bytes, 1240, LAYER.to_le_bytes());
    let result = decode(&r, "part.zdr", &mut Empty).unwrap();
    assert_eq!(result.meshes[0].diffuse, None);
    assert_eq!(result.textures[0].key, 12345);
}

#[test]
fn malformed_geometry_is_rejected() {
    for (pos, value) in [(83, 0x60), (459, 0x50), (2176, 0), (2204, 3), (848, 32)] {
        let mut r = fixture();
        r.bytes[pos] = value;
        assert!(decode(&r, "bad.zft", &mut Empty).is_err(), "field {pos}");
    }
    let mut r = fixture();
    for size in (0..2214).rev() {
        r.bytes.truncate(size);
        assert!(decode(&r, "bad.zdd", &mut Empty).is_err());
    }
}

#[test]
fn quantized_positions_and_packed_normals() {
    let mut r = fixture();
    r.bytes[848] = 8;
    r.bytes[852] = 4;
    r.bytes[656] = 52;
    r.bytes[904] = 24;
    // Axis 1 reorders x,y,z to y,z,x. Y is split between bits 0..7 and 32..47.
    let packed = (2u64 << 8) | 3 | (1 << 32) | (4 << 48);
    put(&mut r.bytes, 2048, packed.to_le_bytes());
    put(&mut r.bytes, 2156, 1u32.to_le_bytes());
    for off in [2160, 2164, 2168] {
        put(&mut r.bytes, off, 1.0f32.to_le_bytes());
    }
    put(
        &mut r.bytes,
        2100,
        (512u32 | (512 << 10) | (1023 << 20)).to_le_bytes(),
    );
    let model = decode(&r, "piece.zdr", &mut Empty).unwrap();
    let v = &model.meshes[0].vertices[0];
    assert_eq!(v.pos, [259., 4., 2.]);
    assert!(v.normal[2] > 0.999);
}

#[test]
fn palette_coordinates_on_wheel_surfaces_do_not_bind_rgb() {
    let mut r = fixture();
    r.bytes[872] = 4;
    r.bytes[736] = 64;
    r.bytes[2115] = 35;
    let shader = Shader {
        effect: 0x99ad6fc9,
        maps: BTreeMap::from([(LAYER, 111), (LAYER_DIFFUSE, 222)]),
    };
    let mut palette = [[0.; 3]; 256];
    palette[35] = [0.25, 0.24, 0.24];
    let mesh = Reader::new(&r)
        .unwrap()
        .mesh(320, &shader, Some(&palette), &mut Budget::default(), 4)
        .unwrap();
    assert_eq!(mesh.vertices[0].color, palette[35]);
    assert_eq!(mesh.diffuse, None);
}

#[test]
fn damaged_shader_preserves_geometry_and_warns() {
    let mut r = fixture();
    r.bytes[1019] = 0x60;
    let m = decode(&r, "ordinary.zdd", &mut Empty).unwrap();
    assert_eq!(m.meshes.len(), 1);
    assert!(m.textures.is_empty());
    assert!(m.warnings[0].contains("materials"));
}

#[test]
fn rejects_bogus_page_sizes() {
    for size in [0, usize::MAX, 2304] {
        let mut r = fixture();
        r.virtual_size = size;
        assert!(decode(&r, "bad.zft", &mut Empty).is_err());
    }
}
