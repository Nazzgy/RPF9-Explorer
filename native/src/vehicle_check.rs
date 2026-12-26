//! Structural inspection of the first single-stem loose vehicle package.
//! No archive discovery, registration, rendering or simulation is performed.
use crate::{
    model::{self, ModelContext},
    types::Resource,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};
use vicerpf_core::hash::{joaat, name64};

#[derive(Debug, Default)]
pub struct Report {
    /// Supported preview triangles in High, Mid, Low, Base order.
    pub triangles: [usize; 4],
    /// Three preview levels each for the normal and pickup distant drawables.
    pub batches: [[usize; 3]; 2],
    pub handling_modes: usize,
    pub diagnostics: Vec<String>,
}

fn read(path: &Path, version: u32) -> Result<Resource> {
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_file(), "Expected a regular loose file");
    let mut file = fs::File::open(path)?;
    let mut header = [0u8; 16];
    file.read_exact(&mut header)?;
    let v = word(&header, 8)?;
    let p = word(&header, 12)?;
    ensure!(
        &header[..4] == b"RSC8"
            && word(&header, 4)? == version
            && 0x1f00 + ((v & 15) << 4) + (p & 15) == version,
        "Invalid RSC8 version or page flags"
    );
    let virtual_size = (v & !15) as usize;
    let physical = (p & !15) as usize;
    ensure!(
        (1..=64 << 20).contains(&virtual_size)
            && physical < 1 << 28
            && (physical == 0) == (version == 0x1f03)
            && meta.len() == 16 + (virtual_size + physical) as u64,
        "Invalid RSC8 page sizes"
    );
    let mut bytes = vec![0; virtual_size + physical];
    file.read_exact(&mut bytes)?;
    Ok(Resource {
        bytes,
        virtual_size,
    })
}

fn span(data: &[u8], at: usize, len: usize) -> Result<&[u8]> {
    data.get(at..)
        .and_then(|b| b.get(..len))
        .context("Truncated resource field")
}
fn short(data: &[u8], at: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(span(data, at, 2)?.try_into()?) as usize)
}
fn word(data: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(span(data, at, 4)?.try_into()?))
}
fn long(data: &[u8], at: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(span(data, at, 8)?.try_into()?))
}
fn ptr(data: &[u8], at: usize) -> Result<usize> {
    let pos = long(data, at)?.wrapping_sub(0x50000000);
    ensure!(pos < data.len() as u64, "Invalid virtual pointer");
    Ok(pos as usize)
}
fn label(data: &[u8], field: usize) -> Result<&str> {
    let text = &data[ptr(data, field)?..];
    let len = text
        .iter()
        .take(120)
        .position(|x| *x == 0)
        .context("Unterminated label")?;
    ensure!(len > 0, "Empty label");
    Ok(std::str::from_utf8(&text[..len])?)
}

struct Offline;
impl ModelContext for Offline {
    fn read(&mut self, _: &str, _: &str, _: u64, _: &str) -> Result<Resource> {
        bail!("No archive in loose check")
    }
    fn name(&self, _: u64) -> Option<String> {
        None
    }
    fn palette(&mut self) -> Option<Vec<[u8; 3]>> {
        None
    }
}

fn wheels(data: &[u8], draw: usize) -> Result<Vec<(String, usize)>> {
    if long(data, draw + 144)? != 0 {
        let header = ptr(data, draw + 144)?;
        span(data, header, 104)?;
        for offset in [40, 56] {
            let count = word(data, header + offset)? as usize;
            if count == 0 {
                continue;
            }
            let start = ptr(data, header + offset + 8)?;
            ensure!(count <= 4096, "Invalid joint limit count");
            let size = count * 48;
            span(data, start, size)?;
            ensure!(
                start + size <= header || start >= header + 104,
                "Joint limits overlap the joint header"
            );
        }
    }
    let sk = ptr(data, draw + 24)?;
    let n = short(data, sk + 108)?;
    ensure!((1..=4096).contains(&n), "Invalid bone count");
    let base = ptr(data, sk + 40)?;
    // The release path reads this independently from the skeleton count.
    ensure!(
        base >= 16 && long(data, base - 16)? == n as u64,
        "Invalid bone array allocation count"
    );
    ensure!(
        long(data, base - 8)? == 0,
        "Invalid bone array reserved field"
    );
    span(data, base, n * 80)?;
    let mut names = BTreeSet::new();
    let mut bones = Vec::new();
    let mut mapped = 0;
    for i in 0..n {
        let row = base + 80 * i;
        if short(data, row + 66)? & 0x0004 != 0 {
            mapped += 1;
        }
        let key = label(data, row + 48)?;
        let parent = short(data, row + 70)?;
        ensure!(
            names.insert(key)
                && word(data, row + 28)? == joaat(key)
                && short(data, row + 72)? == i
                && if i == 0 {
                    parent == 65535 && key == "chassis"
                } else {
                    parent < i
                },
            "Invalid or duplicate joint {key}"
        );
        bones.push((key.to_owned(), parent));
    }
    ensure!(
        short(data, sk + 118)? == mapped,
        "Invalid mapped bone count"
    );
    Ok(bones)
}

fn physics(data: &[u8], bone_count: usize) -> Result<()> {
    let ng = short(data, 52)?;
    let nc = short(data, 54)?;
    if ng == 0 && nc == 0 && long(data, 32)? == 0 && long(data, 40)? == 0 {
        return Ok(());
    }
    ensure!(ng > 0 && nc >= ng, "Incomplete group or child array");
    let groups = ptr(data, 32)?;
    let children = ptr(data, 40)?;
    // Both arrays own a 64-bit count, but only children have a padded header.
    ensure!(
        groups % 16 == 8 && long(data, groups - 8)? == ng as u64,
        "Invalid group allocation header"
    );
    ensure!(
        children >= 16
            && children % 16 == 0
            && long(data, children - 16)? == nc as u64
            && long(data, children - 8)? == 0,
        "Invalid child allocation header"
    );
    span(data, groups, ng * 112)?;
    span(data, children, nc * 80)?;
    ensure!(
        groups + ng * 112 <= children - 16 || children + nc * 80 <= groups - 8,
        "Group and child allocations overlap"
    );
    // In authored fragments each group owns one consecutive run of children.
    let mut cursor = 0;
    for i in 0..ng {
        let group = groups + 112 * i;
        let start = short(data, group + 26)?;
        let end = short(data, group + 28)?;
        ensure!(
            short(data, group + 16)? < bone_count,
            "Invalid bone in group {i}"
        );
        ensure!(
            start == cursor && start < end && end <= nc,
            "Invalid child range for group {i}"
        );
        for j in start..end {
            let child = children + 80 * j;
            ensure!(
                short(data, child + 72)? == i && short(data, child + 74)? == j,
                "Invalid binding for child {j} in group {i}"
            );
        }
        cursor = end;
    }
    ensure!(cursor == nc, "Unassigned children");
    Ok(())
}

fn deformation(data: &[u8], bones: &[(String, usize)]) -> Result<()> {
    if long(data, 160)? == 0 {
        return Ok(());
    }
    let grid = ptr(data, 160)?;
    // Only the authored single-body layout uses this inheritance rule.
    if word(data, grid)? != 675 || short(data, grid + 56)? != 1 {
        return Ok(());
    }
    ensure!(
        short(data, grid + 40)? == bones.len(),
        "Deformation marker count differs from skeleton"
    );
    let markers = ptr(data, grid + 32)?;
    span(data, markers, 48 * bones.len())?;
    let cells = short(data, grid + 104)?;
    ensure!(cells > 0, "Empty deformation grid");
    span(data, ptr(data, grid + 96)?, 32 * cells)?;
    // wheels() guarantees parent-before-child order. A marked parent has
    // already been checked back to the first marked joint in its chain.
    for (i, (name, parent)) in bones.iter().enumerate() {
        let at = markers + 48 * i;
        let flags = short(data, at)?;
        let cell = short(data, at + 8)?;
        ensure!(
            short(data, at + 2)? == *parent,
            "Wrong marker parent for {name}"
        );
        let inherits =
            flags & 0x200 != 0 && *parent < i && short(data, markers + 48 * parent)? & 0x200 != 0;
        if flags & 0x200 != 0 && !inherits {
            ensure!(
                flags & 1 != 0 && cell < cells,
                "Missing deformation cell at chain head {name}"
            );
        }
        ensure!(
            cell < cells || (cell == 0xffff && flags & 1 == 0),
            "Invalid deformation cell for {name}"
        );
    }
    Ok(())
}

fn check_mounts(bones: &[(String, usize)], report: &mut Report) {
    let parents: BTreeMap<&str, &str> = bones
        .iter()
        .filter_map(|(name, parent)| bones.get(*parent).map(|p| (name.as_str(), p.0.as_str())))
        .collect();
    let sides = ["lf", "rf", "lr", "rr"];
    // The basic four-wheel rig may omit the entire attachment set. Other
    // axle arrangements do not follow this preset's shared rear suspension.
    let extended = sides
        .iter()
        .all(|side| parents.contains_key(format!("wheel_{side}").as_str()))
        && !parents.keys().any(|name| {
            name.starts_with("wheel_lm")
                || name.starts_with("wheel_rm")
                || (name.starts_with("wheel_") && name.ends_with("_inr"))
        })
        && sides.iter().any(|side| {
            ["spacer_sus", "spacer_wheel", "brakedisc"]
                .iter()
                .any(|part| parents.contains_key(format!("{part}_{side}").as_str()))
        });
    for side in sides {
        let camber = format!("camber_{side}");
        let turn = format!("wheel_turn_{side}");
        let mount = if side.ends_with('f') {
            turn.as_str()
        } else {
            camber.as_str()
        };
        let parent = |key: &str| parents.get(key).copied();
        let spacer = format!("spacer_sus_{side}");
        if extended {
            let suspension = if side.ends_with('f') {
                format!("suspension_{side}")
            } else {
                "suspension_r".to_owned()
            };
            for (child, expected) in [
                (spacer.clone(), suspension),
                (mount.to_owned(), spacer.clone()),
                (format!("spacer_wheel_{side}"), camber.clone()),
                (format!("brakedisc_{side}"), format!("hub_{side}")),
            ] {
                if parent(&child) != Some(expected.as_str()) {
                    report.diagnostics.push(format!("INCOMPLETE: expected {child} under {expected} in the four-wheel authoring layout"));
                }
            }
        }
        let axle = if parent(mount) == Some(&spacer) && side.ends_with('r') {
            parent(&spacer)
        } else {
            parent(mount)
        };
        if parent(&format!("wheel_{side}")) != Some(&camber)
            || parent(&format!("hub_{side}")) != Some(&camber)
            || (side.ends_with('f') && parent(&camber) != Some(&turn))
            || axle.is_none()
            || parent(&format!("wheel_{side}_drive")) != axle
        {
            report.diagnostics.push(format!("INCOMPLETE: {side} wheel, hub and drive hierarchy differs from the four-wheel authoring layout"));
        }
    }
}

// The resource loader relocates each texture name chain in place. Offline
// readers can follow a shared pointer twice, but a second relocation fails.
fn texture_ownership(data: &[u8], draw: usize) -> Result<()> {
    let group = ptr(data, draw + 16)?;
    let mut objects = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut claim = |handle: usize| -> Result<()> {
        let name = ptr(data, handle + 48)?;
        span(data, name, 16)?;
        ensure!(
            objects.insert(handle) && names.insert(name),
            "Shared texture handle or name"
        );
        Ok(())
    };
    if long(data, group + 8)? != 0 {
        let dictionary = ptr(data, group + 8)?;
        let list = ptr(data, dictionary + 48)?;
        for i in 0..short(data, dictionary + 56)? {
            claim(ptr(data, list + i * 8)?)?;
        }
    }
    let shaders = ptr(data, group + 16)?;
    let count = short(data, group + 24)?;
    ensure!((1..=4096).contains(&count), "Invalid shader count");
    for i in 0..count {
        let shader = ptr(data, shaders + 8 * i)?;
        if long(data, shader + 32)? == 0 {
            continue;
        }
        let params = ptr(data, shader + 32)?;
        let n = span(data, params + 1, 1)?[0] as usize;
        if n == 0 {
            continue;
        }
        let table = ptr(data, shader + 16)?;
        for j in 0..n {
            let at = table + (word(data, params + 12 + j * 8)? as usize / 4) * 8;
            if long(data, at)? != 0 {
                claim(ptr(data, at)?)?;
            }
        }
    }
    Ok(())
}

// The preview decoder reads the first list. Switch only that pointer in memory
// for each requested slot, reusing the meshlet, vertex and material validation.
fn geometry<const N: usize>(r: &mut Resource, draw: usize) -> Result<[usize; N]> {
    texture_ownership(&r.bytes[..r.virtual_size], draw)?;
    let mut counts = [0; N];
    let first = draw + 80;
    for (i, total) in counts.iter_mut().enumerate() {
        let src = first + 8 * i;
        let data = &r.bytes[..r.virtual_size];
        let list = ptr(data, src)?;
        ensure!(
            (1..=4096).contains(&short(data, list + 8)?),
            "Empty drawable slot {i}"
        );
        r.bytes.copy_within(src..src + 8, first);
        let mesh = model::decode(r, "loose", &mut Offline)
            .with_context(|| format!("Geometry slot {i}"))?;
        ensure!(
            mesh.warnings.is_empty(),
            "INCOMPLETE: slot {i}: {:?}",
            mesh.warnings
        );
        *total = mesh.meshes.iter().map(|m| m.indices.len() / 3).sum();
        ensure!(*total > 0, "INCOMPLETE: no supported triangles in slot {i}");
    }
    Ok(counts)
}

// A PSO link is a one-based block number and a byte offset within that block.
// Follow typed references from the root, never a search for the key in raw data.
struct Pso<'a> {
    root: u64,
    blocks: Vec<(u32, &'a [u8])>,
    types: BTreeMap<u32, usize>,
}
impl<'a> Pso<'a> {
    fn parse(data: &'a [u8]) -> Result<Self> {
        ensure!(
            span(data, 16, 4)? == b"0DRP" && word(data, 20)? == 122,
            "Invalid PSO header"
        );
        let count = short(data, 76)?;
        let n = short(data, 72)?;
        ensure!(
            (1..=4096).contains(&count) && (1..=4096).contains(&n),
            "Invalid PSO table counts"
        );
        let mut types = BTreeMap::new();
        let base = ptr(data, 40)?;
        for i in 0..n {
            let at = base + 32 * i;
            let fields = short(data, at + 30)?;
            if fields > 0 {
                span(data, ptr(data, at + 16)?, 16 * fields)?;
            }
            ensure!(
                types
                    .insert(word(data, at)?, word(data, at + 24)? as usize)
                    .is_none(),
                "Duplicate PSO type"
            );
        }
        let mut blocks = Vec::new();
        let base = ptr(data, 56)?;
        for i in 0..count {
            let at = base + 16 * i;
            let size = word(data, at + 4)? as usize;
            let bytes = if size == 0 {
                &data[..0]
            } else {
                span(data, ptr(data, at + 8)?, size)?
            };
            blocks.push((word(data, at)?, bytes));
        }
        let root = word(data, 32)? as u64;
        ensure!((1..=count as u64).contains(&root), "Invalid PSO root index");
        Ok(Self {
            root,
            blocks,
            types,
        })
    }
    fn resolve(&self, id: u64, kind: u32, size: usize) -> Result<&'a [u8]> {
        let index = (id & 0xfffff) as usize;
        ensure!(index > 0 && id >> 56 == 0, "Invalid PSO reference");
        let &(tag, data) = self.blocks.get(index - 1).context("Missing PSO block")?;
        ensure!(
            tag == kind,
            "Unexpected PSO block {tag:08X}, expected {kind:08X}"
        );
        span(data, (id >> 20) as usize, size)
    }
    fn typed(&self, id: u64, kind: u32, size: usize) -> Result<&'a [u8]> {
        ensure!(
            self.types.get(&kind) == Some(&size),
            "Missing or wrong PSO type {kind:08X}"
        );
        self.resolve(id, kind, size)
    }
    fn array(&self, row: &[u8], off: usize, kind: u32, stride: usize) -> Result<&'a [u8]> {
        let n = short(row, off + 8)?;
        ensure!(
            n > 0 && n == short(row, off + 10)?,
            "INCOMPLETE: invalid PSO array {kind:08X}"
        );
        self.resolve(long(row, off)?, kind, n * stride)
    }
    fn owner(&self, kind: u32, size: usize, stem: &str) -> Result<&'a [u8]> {
        let root = self.typed(self.root, 0xd25ffb01, 184)?;
        ensure!(
            word(root, 40)? == 1 && word(root, 44)? == 1,
            "Expected one metadata owner"
        );
        let list = self.resolve(long(root, 48)?, 7, 8)?;
        let row = self.typed(long(list, 0)?, kind, size)?;
        ensure!(
            long(row, 8)? == name64(stem),
            "Wrong metadata owner for {stem}"
        );
        Ok(row)
    }
    fn values(&self, row: &[u8], off: usize, kind: u32, stride: usize) -> Result<usize> {
        let count = word(row, off)? as usize;
        ensure!(
            (1..=65535).contains(&count) && word(row, off + 4)? as usize == count,
            "Invalid value count"
        );
        self.resolve(long(row, off + 8)?, kind, count * stride)?;
        Ok(count)
    }
    fn appearance(&self, stem: &str) -> Result<()> {
        let row = self.owner(0xf14244fd, 192, stem)?;
        let colors = self.array(row, 24, 0x8b464cf4, 64)?;
        let surfaces = self.array(row, 40, 0x578f6a03, 40)?;
        ensure!(
            colors.len() == 64 && surfaces.len() == 40 && word(colors, 52)? == word(surfaces, 32)?,
            "INCOMPLETE: expected one linked colour and surface set"
        );
        let n = self.values(colors, 0, 0x3d9aef8b, 12)?;
        for (src, field, kind, stride) in [
            (colors, 16, 0x13, 2),
            (colors, 32, 0x13, 2),
            (surfaces, 0, 0xf5908771, 36),
            (surfaces, 16, 0x13, 2),
            (row, 56, 0xb5feb11f, 6),
            (row, 88, 1, 1),
        ] {
            ensure!(
                self.values(src, field, kind, stride)? == n,
                "Mismatched surface table lengths"
            );
        }
        Ok(())
    }
    fn hull(&self, stem: &str) -> Result<()> {
        let row = self.owner(0x9db7742e, 80, stem)?;
        let grid = self.array(row, 16, 0xa8aa3845, 40)?;
        let points = self.array(row, 32, 0xc33a3557, 24)?;
        let ids = self.array(row, 48, 0x14, 4)?;
        self.array(row, 64, 0x504d1013, 48)?;
        let step = f32::from_bits(word(grid, 0)?);
        ensure!(
            grid.len() == 40
                && step.is_finite()
                && step > 0.
                && u64::from(word(grid, 8)?) * u64::from(word(grid, 12)?) == (ids.len() / 4) as u64,
            "Invalid hull grid"
        );
        let mut occupied = false;
        for id in ids.as_chunks::<4>().0 {
            let index = word(id, 0)?;
            if index != u32::MAX {
                ensure!((index as usize) < points.len() / 24, "Invalid hull point");
                occupied = true;
            }
        }
        ensure!(occupied, "INCOMPLETE: empty hull");
        Ok(())
    }
    fn interior(&self) -> Result<()> {
        // This type has no vehicle key; the only owner identity is the file stem.
        let root = self.typed(self.root, 0xec238d86, 48)?;
        for j in [0, 4, 8] {
            let lo = f32::from_bits(word(root, j)?);
            let hi = f32::from_bits(word(root, j + 16)?);
            ensure!(
                lo.is_finite() && hi.is_finite() && hi > lo,
                "Invalid interior extents"
            );
        }
        for item in self.array(root, 32, 0x2a27943c, 128)?.as_chunks::<128>().0 {
            let n = self.array(item, 16, 0x960fa692, 16)?.len() / 16;
            ensure!(
                self.array(item, 32, 0x7a8062ac, 4)?.len() / 4 == n
                    && self.array(item, 48, 0x789c82fa, 64)?.len() / 64 == n,
                "Inconsistent interior tree"
            );
            let vertices = self.array(item, 64, 0x33, 16)?.len() / 16;
            for idx in self.array(item, 80, 0xd4d0a753, 6)?.as_chunks::<2>().0 {
                ensure!(short(idx, 0)? < vertices, "Invalid interior triangle");
            }
        }
        Ok(())
    }
    fn map(
        &self,
        row: &[u8],
        off: usize,
        kind: u32,
        stride: usize,
    ) -> Result<BTreeMap<u32, &'a [u8]>> {
        let size = 16 + stride * 16;
        ensure!(
            word(row, off)? == 2 && self.types.get(&kind) == Some(&size),
            "Invalid handling bucket layout"
        );
        let pages = self.resolve(long(row, off + 8)?, kind, 2 * size)?;
        let mut values = BTreeMap::new();
        for (page, chunk) in pages.chunks_exact(size).enumerate() {
            for (slot, &control) in chunk[..16].iter().enumerate() {
                if control == 128 {
                    continue;
                }
                let entry = span(chunk, 16 + slot * stride, stride)?;
                let key = word(entry, 0)?;
                ensure!(
                    control as u32 == key & 127
                        && page == (key as usize >> 7) & 1
                        && values.insert(key, &entry[8..]).is_none(),
                    "Invalid handling key, bucket or duplicate"
                );
            }
        }
        ensure!(
            values.len() == word(row, off + 4)? as usize,
            "Handling map occupancy mismatch"
        );
        Ok(values)
    }
    fn handling(&self, stem: &str) -> Result<usize> {
        const KEYS: [u32; 6] = [
            0x64662362, 0xc6843454, 0x33cc3801, 0xa70e3a03, 0x4ff09a83, 0x535f18da,
        ];
        let row = self.owner(0xb027d799, 32, stem)?;
        let owners = self.map(row, 16, 0x101, 32)?;
        ensure!(owners.len() == 1, "INCOMPLETE: expected one handling owner");
        let owner = owners.get(&joaat(stem)).context("Wrong handling JOAAT")?;
        let modes = self.map(owner, 0, 0x103, 464)?;
        // Full six-mode maps occur with either flag. The nested map's count
        // and its occupied slots determine whether the curves are present.
        ensure!(owner[16] <= 1, "Invalid handling Boolean");
        for (&key, &m) in &modes {
            ensure!(
                KEYS.contains(&key) && word(m, 0)? == key,
                "Unregistered handling mode"
            );
            for i in 0..8 {
                ensure!(
                    f32::from_bits(word(m, 4 + 4 * i)?).is_finite(),
                    "Invalid handling scalar"
                );
            }
            for (i, n) in [4usize, 4, 2, 2, 4, 4, 0, 0, 4, 4].into_iter().enumerate() {
                let at = 40 + 40 * i;
                ensure!(
                    word(m, at + 32)? as usize == n,
                    "INCOMPLETE: wrong handling curve length"
                );
                for j in 0..n {
                    ensure!(
                        f64::from_bits(long(m, at + 8 * j)?).is_finite(),
                        "Invalid handling coefficient"
                    );
                }
            }
        }
        Ok(modes.len())
    }
}

fn inspect(
    r: &mut Resource,
    stem: &str,
    suffix: &str,
    report: &mut Report,
    skeleton: &mut Option<Vec<(String, usize)>>,
) -> Result<()> {
    let data = &r.bytes[..r.virtual_size];
    if suffix.ends_with(".zmt") {
        let db = Pso::parse(data)?;
        match suffix {
            "_vehicleinfostr.zmt" => db.appearance(stem)?,
            "_hullinfo.zmt" => db.hull(stem)?,
            "_interior_bounds.zmt" => db.interior()?,
            "_handlinginfo.zmt" => {
                let n = db.handling(stem)?;
                report.handling_modes = n;
                if n != 6 {
                    report.diagnostics.push(format!(
                        "INCOMPLETE: handlinginfo contains {n}/6 registered modes"
                    ));
                }
                report
                    .diagnostics
                    .push("Handling calibration and runtime behaviour unverified".into());
            }
            _ => bail!("Unknown metadata file"),
        }
    } else if let Some(part) = suffix.strip_suffix(".zft") {
        let expected = format!("{stem}{part}");
        let draw = ptr(data, 24)?;
        ensure!(
            label(data, 168)? == expected
                && ptr(data, 168)? == ptr(data, ptr(data, 16)? + 24)?
                && label(data, draw + 168)? == format!("{expected}.#ft"),
            "Wrong ZFT fragment, archetype or drawable ID"
        );
        let bones = wheels(data, draw)?;
        physics(data, bones.len()).context("Invalid fragment physics")?;
        if part.is_empty() {
            deformation(data, &bones).context("Invalid Base deformation")?;
        }
        if let Some(other) = skeleton {
            ensure!(
                other == &bones,
                "Different bone hierarchy across vehicle fragments"
            );
        } else {
            check_mounts(&bones, report);
            *skeleton = Some(bones);
        }
        match part {
            "_hi" => report.triangles[0] = geometry::<1>(r, draw)?[0],
            "_mid" => report.triangles[1..3].copy_from_slice(&geometry::<2>(r, draw)?),
            "" => report.triangles[3] = geometry::<1>(r, draw)?[0],
            _ => bail!("Unknown fragment"),
        }
    } else {
        let part = suffix.strip_suffix(".zdr").context("Unknown drawable")?;
        ensure!(
            label(data, 168)? == format!("{stem}{part}.#dr"),
            "Wrong ZDR label"
        );
        let table = ptr(data, ptr(data, 16)? + 8)?;
        let texture = ptr(data, ptr(data, table + 48)?)?;
        let name = format!("{stem}_distant");
        ensure!(
            short(data, table + 56)? == 1
                && word(data, ptr(data, table + 32)?)? == joaat(&name)
                && long(data, ptr(data, texture + 48)? + 8)? == name64(&name),
            "Wrong distant texture identity"
        );
        let counts = geometry::<3>(r, 0)?;
        ensure!(
            counts[0] > counts[1] && counts[1] > counts[2],
            "Expected three progressive distant LODs"
        );
        report.batches[usize::from(part.starts_with("_pickup"))] = counts;
    }
    Ok(())
}

const FILES: [(&str, u32); 9] = [
    ("_hi.zft", 0x1f62),
    ("_mid.zft", 0x1f62),
    (".zft", 0x1f62),
    ("_batchlod.zdr", 0x1fb1),
    ("_pickup_batchlod.zdr", 0x1fb1),
    ("_interior_bounds.zmt", 0x1f03),
    ("_hullinfo.zmt", 0x1f03),
    ("_vehicleinfostr.zmt", 0x1f03),
    ("_handlinginfo.zmt", 0x1f03),
];

/// Inspect nine files without following symlinks to another package or loading a game.
/// A structurally readable but uncalibrated package carries INCOMPLETE diagnostics.
pub fn check(folder: &Path, stem: &str) -> Result<Report> {
    ensure!(
        (1..=48).contains(&stem.len())
            && stem.as_bytes()[0].is_ascii_lowercase()
            && stem
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            && !matches!(stem, "aux" | "con" | "nul" | "prn")
            && !(stem.len() == 4
                && (stem.starts_with("com") || stem.starts_with("lpt"))
                && matches!(stem.as_bytes()[3], b'1'..=b'9')),
        "Invalid vehicle ID"
    );
    ensure!(
        folder.symlink_metadata()?.is_dir(),
        "Expected a loose vehicle folder"
    );
    let missing: Vec<_> = FILES
        .iter()
        .map(|(suffix, _)| format!("{stem}{suffix}"))
        .filter(|file| !folder.join(file).is_file())
        .collect();
    ensure!(
        missing.is_empty(),
        "INCOMPLETE: missing {}",
        missing.join(", ")
    );
    let mut report = Report::default();
    let mut skeleton = None;
    for (suffix, version) in FILES {
        let file = format!("{stem}{suffix}");
        let mut resource = read(&folder.join(&file), version).with_context(|| file.clone())?;
        inspect(&mut resource, stem, suffix, &mut report, &mut skeleton).with_context(|| file)?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls(extended: bool) -> Vec<(String, usize)> {
        let mut bones = vec![("chassis".to_owned(), 65535)];
        let mut add = |name: String, parent| {
            bones.push((name, parent));
            bones.len() - 1
        };
        let rear = add("suspension_r".into(), 0);
        for side in ["lf", "rf", "lr", "rr"] {
            let front = side.ends_with('f');
            let axle = if front {
                add(format!("suspension_{side}"), 0)
            } else {
                rear
            };
            let spacer = if extended {
                add(format!("spacer_sus_{side}"), axle)
            } else {
                axle
            };
            let upright = if front {
                add(format!("wheel_turn_{side}"), spacer)
            } else {
                spacer
            };
            let camber = add(format!("camber_{side}"), upright);
            let hub = add(format!("hub_{side}"), camber);
            add(format!("wheel_{side}"), camber);
            add(
                format!("wheel_{side}_drive"),
                if front { spacer } else { axle },
            );
            if extended {
                add(format!("spacer_wheel_{side}"), camber);
                add(format!("brakedisc_{side}"), hub);
            }
        }
        bones
    }

    #[test]
    fn wheel_anchors_are_optional_as_a_set() {
        let diagnostics = |bones: &[(String, usize)]| {
            let mut report = Report::default();
            check_mounts(bones, &mut report);
            report.diagnostics
        };
        assert!(diagnostics(&controls(false)).is_empty());
        let complete = controls(true);
        assert!(diagnostics(&complete).is_empty());
        let mut multi_axle = controls(false);
        multi_axle.push(("wheel_lm1".to_owned(), 0));
        multi_axle.push(("brakedisc_lf".to_owned(), 0));
        assert!(diagnostics(&multi_axle).is_empty());
        for key in [
            "brakedisc_rr",
            "spacer_wheel_lf",
            "spacer_sus_rf",
            "spacer_sus_lr",
        ] {
            let mut broken = complete.clone();
            let i = broken.iter().position(|(name, _)| name == key).unwrap();
            broken[i].1 = 0;
            assert!(!diagnostics(&broken).is_empty(), "wrong parent of {key}");
            broken[i].0 = "unrelated".to_owned();
            assert!(!diagnostics(&broken).is_empty(), "missing {key}");
        }
    }
}
