//! Join the first matching vehicle configuration to its paint and wheel resources.
use super::*;
use glam::{Mat4, Quat};
use vicerpf_core::hash::{joaat, name64};

const DATABASE: &str = "packs/base/data/vehicles/vehicle_metadata";
const WHEELS: &str = "levels/americas/vehicles/vehicles_wheels";
const PAINT: u32 = 0x26400a11;
fn is_mount(name: &[u8]) -> bool {
    matches!(
        name.strip_suffix(b"_inr").unwrap_or(name),
        b"wheel_lf"
            | b"wheel_rf"
            | b"wheel_lr"
            | b"wheel_rr"
            | b"wheel_lm"
            | b"wheel_rm"
            | b"wheel_lm1"
            | b"wheel_rm1"
            | b"wheel_lm2"
            | b"wheel_rm2"
            | b"wheel_lm3"
            | b"wheel_rm3"
    )
}

pub(super) struct Recipe {
    pub paint: Option<Vec<[f32; 3]>>,
    pub wheels: BTreeMap<&'static str, u64>,
    suffix: String,
    radius: Option<f32>,
    ratio: f32,
}

struct Region {
    kind: u32,
    len: usize,
    start: usize,
}
struct Database<'a> {
    r: Reader<'a>,
    regions: Vec<Region>,
    stride: BTreeMap<u32, usize>,
    fields: BTreeMap<(u32, u32), usize>,
}
impl<'a> Database<'a> {
    fn parse(source: &'a Resource) -> Result<Self> {
        let r = Reader::new(source)?;
        ensure!(r.bytes::<4>(16)? == *b"0DRP", "Invalid vehicle metadata");
        let offset = |p| -> Result<usize> {
            let value = r.long(p)?;
            let base = match value >> 28 {
                5 => 0,
                6 => r.end,
                _ => bail!("Invalid metadata region"),
            };
            Ok(base + (value as usize & 0xfffffff))
        };
        let mut stride = BTreeMap::new();
        let mut fields = BTreeMap::new();
        let mut regions = vec![];
        let mut total = 0;
        for i in 0..r.short(72)? {
            let p = offset(40)? + 32 * i;
            let kind = r.word(p)?;
            stride.insert(kind, r.word(p + 24)? as usize);
            let n = r.short(p + 30)?;
            total += n;
            ensure!(total <= 500_000, "Excessive metadata fields");
            for j in 0..n {
                let field = offset(p + 16)? + 16 * j;
                fields.insert((kind, r.word(field)?), r.word(field + 4)? as usize);
            }
        }
        let mut rows = 0;
        for i in 0..r.short(76)? {
            let p = offset(56)? + 16 * i;
            let kind = r.word(p)?;
            let len = r.word(p + 4)? as usize;
            let start = if len == 0 { 0 } else { offset(p + 8)? };
            ensure!(start + len <= r.data.len(), "Truncated metadata region");
            if let Some(&size) = stride.get(&kind).filter(|&&s| s > 0) {
                rows += len / size;
                ensure!(rows <= 2_000_000, "Too many metadata rows");
            }
            regions.push(Region { kind, len, start });
        }
        Ok(Self {
            r,
            regions,
            stride,
            fields,
        })
    }
    fn rows(&self, kind: u32) -> impl Iterator<Item = usize> + '_ {
        let stride = self.stride.get(&kind).copied().unwrap_or(0);
        self.regions
            .iter()
            .filter(move |r| r.kind == kind && stride != 0)
            .flat_map(move |r| (0..r.len / stride).map(move |i| r.start + i * stride))
    }
    fn field(&self, kind: u32, id: u32) -> Result<usize> {
        self.fields
            .get(&(kind, id))
            .copied()
            .context("Missing configuration field")
    }
    fn array(&self, p: usize, width: usize) -> Result<std::ops::Range<usize>> {
        let n = self.r.word(p)? as usize;
        if n == 0 {
            return Ok(0..0);
        }
        let reference = self.r.long(p + 8)?;
        let region = self
            .regions
            .get(((reference & 0xfffff) as usize).wrapping_sub(1))
            .context("Invalid PSO array")?;
        let rel = ((reference >> 20) & 0xfffffffff) as usize;
        ensure!(
            n <= 1_000_000 && rel + n * width <= region.len,
            "Truncated PSO array"
        );
        let start = region.start + rel;
        Ok(start..start + n * width)
    }
    fn values(&self, p: usize) -> Result<Vec<u32>> {
        self.array(p, 4)?
            .step_by(4)
            .map(|pos| self.r.word(pos))
            .collect()
    }
    fn config(&self, stem: &str) -> Result<Option<usize>> {
        let mut presets = BTreeSet::new();
        let key = name64(stem);
        for p in self.rows(0x78814510) {
            if self.r.long(p + self.field(0x78814510, 0x9629979a)?)? == key {
                presets.insert(self.r.word(p + self.field(0x78814510, 0xe6e17f14)?)?);
            }
        }
        for p in self.rows(0x51019114) {
            if presets.contains(&self.r.word(p + self.field(0x51019114, 0x7204a391)?)?) {
                return Ok(Some(p));
            }
        }
        Ok(None)
    }
    fn selected(&self, kind: u32, keys: &BTreeSet<u32>) -> Result<Vec<usize>> {
        let mut result = vec![];
        for p in self.rows(kind) {
            if keys.contains(&self.r.word(p + 8)?) {
                result.push(p);
            }
        }
        Ok(result)
    }
    fn colors(
        &self,
        body: &Database<'_>,
        keys: &BTreeSet<u32>,
        paint: [u8; 3],
        ctx: &mut impl ModelContext,
    ) -> Result<Vec<[f32; 3]>> {
        let mut ids = body
            .rows(0x3d9aef8b)
            .take(256)
            .map(|p| body.r.word(p))
            .collect::<Result<Vec<_>>>()?;
        ensure!(ids.len() == 256, "Missing part colors");
        let mut groups = BTreeMap::new();
        for p in self.selected(0x6225734f, keys)? {
            if self.r.word(p + 20)? == 1 {
                groups.insert(self.r.word(p + 16)?, self.array(p + 24, 1)?);
            }
        }
        let mut assignments = BTreeMap::new();
        for p in self.selected(0xb94308f5, keys)? {
            assignments.insert(self.r.word(p + 16)?, self.r.word(p + 24)?);
        }
        for p in self.selected(0x501ff112, keys)? {
            if self.r.byte(p + 28)? == 0 {
                continue;
            }
            if let Some(group) = groups.get(&self.r.word(p + 20)?) {
                let color = *assignments.get(&self.r.word(p + 16)?).unwrap_or(&PAINT);
                for i in group.clone() {
                    ids[self.r.byte(i)? as usize] = color;
                }
            }
        }
        let mut table = BTreeMap::new();
        for p in self.rows(0xf1379639) {
            table.insert(self.r.word(p + 8)?, p);
        }
        let palette = ctx.palette().unwrap_or_default();
        let mut rgb = Vec::with_capacity(256);
        for id in ids {
            let mut color = paint;
            if id != PAINT
                && let Some(&p) = table.get(&id)
            {
                color = self.r.bytes::<3>(p + 20)?;
                let page = self.r.byte(p + 44)? as usize;
                let row = self.r.word(p + 32)? as usize;
                if color == [0; 3]
                    && row < 256
                    && let Some(c) = palette.get(page * 256 + row)
                {
                    color = *c;
                }
            }
            rgb.push(color.map(|x| x as f32 / 255.));
        }
        Ok(rgb)
    }
}

fn model_name(r: Reader<'_>, key: u64, allow_bare: bool) -> Option<String> {
    let bytes = &r.data[..r.end];
    let mut start = 0;
    for (i, &byte) in bytes.iter().enumerate() {
        if byte.is_ascii_alphanumeric() || byte == b'_' {
            continue;
        }
        let word = &bytes[start..i];
        start = i + 1;
        if !(3..=110).contains(&word.len()) {
            continue;
        }
        let tag = matches!(
            bytes.get(i..i + 4),
            Some([b'.', b'#', b'd' | b'f', b't' | b'r'])
        );
        if !tag && !allow_bare {
            continue;
        }
        let name = std::str::from_utf8(word).ok()?.to_ascii_lowercase();
        for j in 0..if tag { name.len().min(8) } else { 1 } {
            if name64(&name[j..]) == key {
                return Some(name[j..].into());
            }
        }
    }
    None
}

pub(super) fn recipe(
    r: Reader<'_>,
    name: &str,
    ctx: &mut impl ModelContext,
) -> Result<Option<Recipe>> {
    let name = name.to_ascii_lowercase();
    let Some(stem) = name.strip_suffix(".zft") else {
        return Ok(None);
    };
    let key = if stem.len() == 16 {
        u64::from_str_radix(stem, 16).unwrap_or_else(|_| name64(stem))
    } else {
        name64(stem)
    };
    let Some(name) = model_name(r, key, false) else {
        return Ok(None);
    };
    let base = name
        .strip_suffix("_hi")
        .or_else(|| name.strip_suffix("_mid"))
        .unwrap_or(&name);
    let meta =
        |ctx: &mut _, s: &str| ModelContext::read(ctx, "packs.rpf", DATABASE, name64(s), "zmt");
    let Ok(data) = meta(ctx, &format!("{base}/vehicleinfo")) else {
        return Ok(None);
    };
    let info = Database::parse(&data)?;
    let Some(p) = info.config(base)? else {
        return Ok(None);
    };
    let mods = info.values(p + 32)?.into_iter().collect();
    let paint = info.r.bytes::<3>(p + 104)?;
    let data = meta(ctx, "common_vehicle")?;
    let common = Database::parse(&data)?;
    let mut keys = BTreeSet::new();
    let mut car = Recipe {
        paint: None,
        wheels: BTreeMap::new(),
        suffix: name[base.len()..].to_owned(),
        radius: None,
        ratio: 0.7,
    };
    for db in [&info, &common] {
        let mut elements = BTreeMap::new();
        for p in db.rows(0x77f2b89e) {
            elements.insert(db.r.word(p + 8)?, db.r.long(p + 32)?);
        }
        for p in db.selected(0x0caef606, &mods)? {
            keys.extend(db.values(p + 48)?);
            let kind = match db.r.word(p + 12)? {
                0x5fbd8e4d => "rim",
                0x85be39be => "tyre",
                _ => continue,
            };
            if let Some(&id) = db.values(p + 32)?.iter().find_map(|k| elements.get(k)) {
                car.wheels.insert(kind, id);
            }
        }
    }
    for p in common.selected(0x9a172293, &keys)? {
        let ratio = common.r.float(p + 28)?;
        let radius = common.r.float(p + 32)?;
        if ratio > 0.1 && ratio < 1.0 {
            car.ratio = ratio;
        }
        if radius > 0.1 && radius < 2.0 {
            car.radius = Some(radius);
        }
    }
    if let Ok(data) = meta(ctx, &format!("{base}/vehicleinfostr"))
        && let Ok(body) = Database::parse(&data)
    {
        car.paint = common.colors(&body, &keys, paint, ctx).ok();
    }
    Ok(Some(car))
}

struct Mount {
    point: Vec3,
    width: f32,
    radius: f32,
}

fn mounts(r: Reader<'_>, off: usize) -> Result<Vec<Mount>> {
    let skeleton = r.ptr(off + 24)?;
    let count = r.short(skeleton + 108)?;
    ensure!(count <= 4096, "Invalid skeleton");
    let start = r.ptr(skeleton + 40)?;
    let mut world = Vec::<Mat4>::with_capacity(count);
    let mut points = BTreeMap::new();
    for i in 0..count {
        let p = start + 80 * i;
        let parent = r.short(p + 70)?;
        let q = Quat::from_xyzw(
            r.float(p)?,
            r.float(p + 4)?,
            r.float(p + 8)?,
            r.float(p + 12)?,
        );
        ensure!(
            q.length_squared() > 1e-16 && q.is_finite(),
            "Invalid rest pose"
        );
        let local =
            Mat4::from_scale_rotation_translation(r.vec3(p + 32)?, q.normalize(), r.vec3(p + 16)?);
        let transform = world.get(parent).map_or(local, |&m| m * local);
        ensure!(transform.is_finite(), "Invalid bone transform");
        world.push(transform);
        let label = r.ptr(p + 48)?;
        let bytes = &r.data[label..(label + 120).min(r.end)];
        let name = bytes.split(|&v| v == 0).next().unwrap_or_default();
        if is_mount(name) {
            points.insert(
                joaat(std::str::from_utf8(name)?),
                transform.w_axis.truncate(),
            );
        }
    }
    let groups = r.ptr(32)?;
    let children = r.ptr(40)?;
    let bounds = r.ptr(r.ptr(r.ptr(16)? + 32)? + 112)?;
    let mut result = BTreeMap::new();
    for i in 0..r.short(52)? {
        let g = groups + 112 * i;
        let key = r.word(g + 8)?;
        if let Some(&point) = points.get(&key) {
            let child = children + 80 * r.short(g + 26)?;
            let b = r.ptr(bounds + 8 * r.short(child + 74)?)?;
            let width = r.float(b + 32)?;
            let radius = r.float(b + 40)?;
            // A stock BMX tyre has a half-width of 0.02 m.
            if r.data.get(b + 16) == Some(&8)
                && width > 0.001
                && width < 1.
                && radius > 0.05
                && radius < 3.
            {
                result.insert(
                    key,
                    Mount {
                        point,
                        width,
                        radius,
                    },
                );
            }
        }
    }
    Ok(result.into_values().collect())
}

fn instance(mesh: &Mesh, point: Vec3, width: f32, radius: f32) -> Result<Mesh> {
    let mut out = mesh.clone();
    let sign = if point.x > 0. { -1. } else { 1. };
    let scale = Vec3::new(sign * width, sign * radius, radius);
    for v in &mut out.vertices {
        let pos = Vec3::from_array(v.pos) * scale + point;
        ensure!(pos.is_finite(), "Invalid fitted wheel");
        v.pos = pos.to_array();
        v.normal = (Vec3::from_array(v.normal) / scale)
            .normalize_or_zero()
            .to_array();
    }
    Ok(out)
}

impl Recipe {
    fn wheel(&self, ctx: &mut impl ModelContext, id: u64) -> Result<Resource> {
        let raw = ctx.read("levels.rpf", WHEELS, id, "zdr")?;
        if !self.suffix.is_empty()
            && let Some(name) = model_name(Reader::new(&raw)?, id, true)
            && let Ok(variant) =
                ctx.read("levels.rpf", WHEELS, name64(&(name + &self.suffix)), "zdr")
        {
            return Ok(variant);
        }
        Ok(raw)
    }

    pub(super) fn fit(
        &self,
        ctx: &mut impl ModelContext,
        reader: Reader<'_>,
        off: usize,
        model: &mut Model,
        refs: &mut Links,
        budget: &mut Budget,
    ) -> Result<()> {
        let mounts = mounts(reader, off)?;
        if mounts.is_empty() {
            return Ok(());
        }
        for (&kind, &id) in &self.wheels {
            let mut trial = budget.clone();
            let fit = (|| -> Result<(Vec<Mesh>, Links)> {
                let raw = self.wheel(ctx, id)?;
                let wheel = Reader::new(&raw)?;
                let base = wheel.drawables().next().context("No wheel geometry")?;
                let shaders = wheel.shaders(base)?;
                let mut pieces = vec![];
                let mut maps = Links::new();
                wheel.parts(base, |index, g| {
                    let shader = shaders.get(index).context("Missing wheel material")?;
                    if !MASKS.contains(&shader.effect) {
                        pieces.push(wheel.mesh(
                            g,
                            shader,
                            self.paint.as_deref(),
                            &mut trial,
                            mounts.len(),
                        )?);
                        links(&mut maps, shader, "Wheel · ")?;
                    }
                    Ok(())
                })?;
                let ext = pieces
                    .iter()
                    .flat_map(|p| &p.vertices)
                    .fold(Vec3::ZERO, |e, v| e.max(Vec3::from_array(v.pos).abs()));
                let extent = ext.y.max(ext.z);
                ensure!(ext.x > 0. && extent > 0., "Empty wheel");
                let mut fitted = vec![];
                for mount in &mounts {
                    let radius = self.radius.unwrap_or(mount.radius)
                        * if kind == "rim" { self.ratio } else { 1. };
                    for piece in &pieces {
                        fitted.push(instance(
                            piece,
                            mount.point,
                            mount.width / ext.x,
                            radius / extent,
                        )?);
                    }
                }
                Ok((fitted, maps))
            })();
            if let Ok((pieces, maps)) = fit {
                ensure!(
                    refs.len() + maps.keys().filter(|k| !refs.contains_key(*k)).count() <= 16384,
                    "Too many wheel texture links"
                );
                model.meshes.extend(pieces);
                for (key, roles) in maps {
                    refs.entry(key).or_default().extend(roles);
                }
                *budget = trial;
            } else {
                model
                    .warnings
                    .push(format!("Missing or unsupported {kind}"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_axles_and_twins_exclude_helpers() {
        for key in [
            "wheel_lf",
            "wheel_lm1",
            "wheel_rm2",
            "wheel_lm3",
            "wheel_lr_inr",
            "wheel_rm1_inr",
        ] {
            assert!(is_mount(key.as_bytes()), "{key}");
        }
        for key in [
            "wheel_turn_lf",
            "wheel_lm1_drive",
            "wheel_lm1_inr_drive",
            "wheel_lm4",
        ] {
            assert!(!is_mount(key.as_bytes()), "{key}");
        }
    }

    #[test]
    #[ignore = "Set RPF9_BIFF_VIRTUAL to a decoded Biff ZFT virtual block"]
    fn tandem_export_mounts() -> Result<()> {
        let bytes =
            std::fs::read(std::env::var_os("RPF9_BIFF_VIRTUAL").context("Missing fixture")?)?;
        let resource = Resource {
            virtual_size: bytes.len(),
            bytes,
        };
        let r = Reader::new(&resource)?;
        let points = mounts(r, r.ptr(24)?)?;
        assert_eq!(points.len(), 10);
        for y in [3.10, -2.42, -3.71] {
            let axle: Vec<_> = points
                .iter()
                .filter(|m| (m.point.y - y).abs() < 0.02)
                .collect();
            assert_eq!(axle.len(), if y > 0. { 2 } else { 4 });
            assert!(axle.iter().any(|m| m.point.x > 1.2));
            assert!(axle.iter().any(|m| m.point.x < -1.2));
        }
        Ok(())
    }

    #[test]
    fn match_resource_name_only_when_hash_agrees() {
        let r = Resource {
            bytes: b"xTRUCK_hi.#ft\0door.#dr\0".to_vec(),
            virtual_size: 21,
        };
        let page = Reader::new(&r).unwrap();
        assert_eq!(
            model_name(page, name64("truck_hi"), false).as_deref(),
            Some("truck_hi")
        );
        assert_eq!(model_name(page, name64("other"), false), None);
    }

    #[test]
    fn pso_array_checks_region_bounds_and_one_based_reference() {
        let mut bytes = vec![0; 256];
        bytes[16..20].copy_from_slice(b"0DRP");
        bytes[56..64].copy_from_slice(&0x50000060u64.to_le_bytes());
        bytes[76] = 1;
        bytes[100] = 12;
        bytes[104..112].copy_from_slice(&0x60000000u64.to_le_bytes());
        bytes[128] = 2;
        bytes[136..144].copy_from_slice(&(1u64 | (4 << 20)).to_le_bytes());
        bytes[196] = 4;
        bytes[200] = 7;
        let mut resource = Resource {
            bytes,
            virtual_size: 192,
        };
        assert_eq!(
            Database::parse(&resource).unwrap().values(128).unwrap(),
            [4, 7]
        );
        resource.bytes[128] = 3;
        assert!(Database::parse(&resource).unwrap().values(128).is_err());
        resource.bytes[128] = 1;
        resource.bytes[136] = 0;
        assert!(Database::parse(&resource).unwrap().values(128).is_err());
    }

    #[test]
    fn right_wheel_uses_inverse_normal_scale() {
        let mesh = Mesh {
            vertices: vec![Vertex {
                pos: [1.; 3],
                normal: [1.; 3],
                ..Default::default()
            }],
            diffuse: Some(42),
            ..Default::default()
        };
        let rotated = instance(&mesh, Vec3::new(3., 0., 0.), 1., 2.).unwrap();
        assert_eq!(rotated.vertices[0].pos, [2., -2., 2.]);
        let expected = Vec3::new(-2., -1., 1.).normalize();
        assert!(Vec3::from_array(rotated.vertices[0].normal).abs_diff_eq(expected, 1e-6));
        assert_eq!(rotated.diffuse, Some(42));
        assert_eq!(mesh.vertices[0].pos, [1.; 3]);
    }
}
