//! GFX10 S4K/D64K layout, following Blender Tools VI textures.py and gta6x
//! (HolyRoses, MIT). Store arrays are mip-major. Embedded arrays and final
//! cube snapshots instead place a full mip chain in each slice.
use anyhow::{Context, Result, bail, ensure};
use bcpack::pixels;
use half::f16;

pub(super) struct Surface {
    pub width: usize,
    pub height: usize,
    pub layers: usize,
    pub format: u32,
    pub mode: u32,
    pub mips: u32,
    pub non_tail: u32,
    pub volume: bool,
}

pub(super) enum Layout {
    Dictionary,
    Cube,
    Store,
}

pub(super) struct Level {
    pub width: usize,
    pub height: usize,
    pub offset: usize,
    pub length: usize,
    pitch: usize,
    x: usize,
    y: usize,
    z: usize,
    unit: usize,
    pattern: &'static str,
    bc: bool,
}

fn pattern(bytes: usize, large: bool) -> &'static str {
    match (large, bytes) {
        (false, 1) => "xxxxyyyyyxyx",
        (false, 2) => "xxxyyyxyxyx",
        (false, 4) => "xxyyyxyxyx",
        (false, 8) => "xyyxxyxyx",
        (false, 16) => "yyxxyxyx",
        (true, 1) => "xxxyyyxyyxyxyxyx",
        (true, 2) => "xxxyyyxyxyxyxyx",
        (true, 4) => "xxyyyxyxyxyxyx",
        (true, 8) => "xyxxyyxyxyxyx",
        (true, 16) => "xyxyyxyxyxyx",
        _ => unreachable!(),
    }
}
fn dimensions(pattern: &str) -> [usize; 3] {
    ['x', 'y', 'z'].map(|axis| 1 << pattern.matches(axis).count())
}

impl Surface {
    pub fn format_name(&self) -> Result<&'static str> {
        Ok(match self.format {
            10 => "RGBA16F",
            11 => "RGBA16",
            28 => "RGBA8",
            29 => "RGBA8 sRGB",
            41 => "R32F",
            54 => "R16F",
            56 => "R16 UNORM",
            61 => "R8",
            65 => "A8",
            71 => "BC1",
            72 => "BC1 sRGB",
            74 => "BC2",
            75 => "BC2 sRGB",
            77 => "BC3",
            78 => "BC3 sRGB",
            80 => "BC4",
            83 => "BC5",
            87 => "BGRA8",
            91 => "BGRA8 sRGB",
            95 => "BC6H",
            96 => "BC6H signed",
            98 => "BC7",
            99 => "BC7 sRGB",
            f => bail!("Unsupported DXGI format {f}"),
        })
    }

    pub fn level(&self, limit: u32, layer: u32, layout: Layout, capacity: usize) -> Result<Level> {
        let limit = limit.min(4096) as usize;
        let z = layer as usize;
        let dim = self.width.max(self.height);
        ensure!(
            limit > 0 && self.width > 0 && self.height > 0 && z < self.layers,
            "Invalid texture dimensions or layer"
        );
        ensure!(
            self.mips > 0 && self.mips <= dim.ilog2() + 1 && self.non_tail <= self.mips,
            "Invalid mip count"
        );
        self.format_name()?;
        let bc = matches!(self.format,71..=83|95..=99);
        let unit: usize = match self.format {
            61 | 65 => 1,
            54 | 56 => 2,
            28 | 29 | 41 | 87 | 91 => 4,
            10 | 11 | 71 | 72 | 80 => 8,
            _ => 16,
        };
        let block = if bc { 4 } else { 1 };
        let selected = (0..self.mips)
            .find(|i| dim >> i <= limit)
            .unwrap_or(self.mips - 1);
        let width = (self.width >> selected).max(1);
        let height = (self.height >> selected).max(1);
        ensure!(
            width * height <= 4096 * 4096,
            "No mip small enough for preview"
        );
        if self.volume {
            ensure!(
                self.mode == 1 && self.mips == 1 && matches!(self.format, 10 | 54),
                "Unsupported volume layout"
            );
            let pattern = if unit == 2 {
                "xxzyzxyzxyz"
            } else {
                "xzyxzyxzy"
            };
            let [tw, th, td] = dimensions(pattern);
            let pitch = width.div_ceil(tw);
            let length = pitch * height.div_ceil(th) * 4096;
            ensure!(
                length * self.layers.div_ceil(td) <= capacity && length <= 128 << 20,
                "Invalid volume extent"
            );
            return Ok(Level {
                width,
                height,
                offset: length * (z / td),
                length,
                pitch,
                x: 0,
                y: 0,
                z: z % td,
                unit,
                pattern,
                bc,
            });
        }
        ensure!(self.mode <= 3, "Unsupported tile mode {}", self.mode);
        let pattern = pattern(unit, self.mode == 0);
        let [tw, th, _] = dimensions(pattern);
        let tile = tw * th * unit;
        let slots = if self.mode == 0 { 12 } else { 8 };
        let mut tail = None;
        let mut lengths = Vec::new();
        let mut level = Level {
            width,
            height,
            offset: 0,
            length: 0,
            pitch: 0,
            x: 0,
            y: 0,
            z: 0,
            unit,
            pattern,
            bc,
        };
        for i in 0..self.mips {
            let nx = (self.width >> i).max(1).div_ceil(block);
            let ny = (self.height >> i).max(1).div_ceil(block);
            if self.mips > 1
                && i >= self.non_tail
                && nx <= tw / 2
                && ny <= th
                && self.mips - i <= slots
            {
                tail.get_or_insert(i);
            }
            let pitch = nx.div_ceil(tw);
            let length = pitch * ny.div_ceil(th) * tile;
            lengths.push(if tail.is_some() { 0 } else { length });
            if i == selected {
                level.length = length;
                level.pitch = pitch;
                if let Some(first) = tail {
                    let slot = slots - 1 - (i - first);
                    let micro = if slot <= 6 { slot } else { 1 << (slot - 4) };
                    let unpack = |value: u32| {
                        (0..5)
                            .map(|i| (((value >> (2 * i)) & 1) as usize) << i)
                            .sum::<usize>()
                    };
                    let mw =
                        dimensions(&self::pattern(unit, false)[..8 - unit.ilog2() as usize])[0];
                    level.x = unpack(micro >> 1) * mw;
                    level.y = unpack(micro) * 256 / unit / mw;
                    ensure!(level.x + nx <= tw && level.y + ny <= th, "Invalid mip tail");
                }
            }
        }
        let tail_size = if tail.is_some() { tile } else { 0 };
        let stride = lengths.iter().sum::<usize>() + tail_size;
        if matches!(layout, Layout::Dictionary) {
            ensure!(
                stride * self.layers == capacity,
                "Inconsistent embedded texture size"
            );
        }
        ensure!(
            level.length <= 128 << 20 && stride * self.layers <= capacity,
            "Invalid texture extent"
        );
        let start = if lengths[selected as usize] == 0 {
            0
        } else {
            tail_size + lengths[selected as usize + 1..].iter().sum::<usize>()
        };
        level.offset = if !matches!(layout, Layout::Store) {
            start + stride * z
        } else {
            start * self.layers + level.length * z
        };
        Ok(level)
    }
}

fn channel(mut value: usize, axis: u8, pattern: &str) -> usize {
    // D64K R8 swaps the two least significant Y bits.
    if pattern.len() == 16 && axis == b'y' {
        value = (value & !3) | ((value & 1) << 1) | ((value & 2) >> 1);
    }
    let mut result = 0;
    for (i, c) in pattern.bytes().enumerate() {
        if c == axis {
            result |= (value & 1) << i;
            value >>= 1;
        }
    }
    result
}

fn float8(x: f32) -> u8 {
    (x.clamp(0., 1.) * 255.).round_ties_even() as u8
}
fn half8(v: u16) -> u8 {
    float8(f16::from_bits(v).to_f32())
}
fn plain(p: &[u8], fmt: u32) -> [u8; 4] {
    let word = |i: usize| u16::from_le_bytes([p[2 * i], p[2 * i + 1]]);
    match fmt {
        28 | 29 => [p[0], p[1], p[2], p[3]],
        87 | 91 => [p[2], p[1], p[0], p[3]],
        10 => [0, 1, 2, 3].map(|i| half8(word(i))),
        11 => [0, 1, 2, 3].map(|i| float8(word(i) as f32 / 65535.)),
        65 => [255, 255, 255, p[0]],
        _ => {
            let value = match fmt {
                41 => float8(f32::from_le_bytes(p.try_into().unwrap())),
                54 => half8(word(0)),
                56 => float8(word(0) as f32 / 65535.),
                _ => p[0],
            };
            [value, value, value, 255]
        }
    }
}

// Match the Python viewer's RGB565 rounding and integer interpolation.
// The generic BC decoder replicates endpoint bits and rounds interpolants.
fn color_block(block: &[u8], fmt: u32) -> [[u8; 4]; 16] {
    let b = &block[block.len() - 8..];
    let rgb = |v: u16| {
        [
            ((v >> 11) * 255 + 15) / 31,
            (((v >> 5) & 63) * 255 + 31) / 63,
            ((v & 31) * 255 + 15) / 31,
        ]
    };
    let lo = u16::from_le_bytes([b[0], b[1]]);
    let hi = u16::from_le_bytes([b[2], b[3]]);
    let four = lo > hi || fmt > 72;
    let (a, b1) = (rgb(lo), rgb(hi));
    let third = std::array::from_fn(|i| {
        if four {
            (2 * a[i] + b1[i]) / 3
        } else {
            (a[i] + b1[i]) / 2
        }
    });
    let fourth = std::array::from_fn(|i| if four { (a[i] + 2 * b1[i]) / 3 } else { 0 });
    let colors = [a, b1, third, fourth];
    let bits = u64::from_le_bytes(block[..8].try_into().unwrap());
    std::array::from_fn(|j| {
        let sel = ((b[4 + j / 4] >> (2 * (j % 4))) & 3) as usize;
        let [r, g, blue] = colors[sel];
        let alpha = match fmt {
            74 | 75 => (((bits >> (4 * j)) & 15) * 17) as u8,
            77 | 78 => {
                let (x, y) = (block[0] as u16, block[1] as u16);
                let index = ((bits >> (16 + j * 3)) & 7) as u16;
                (match index {
                    0 => x,
                    1 => y,
                    i if x > y => ((8 - i) * x + (i - 1) * y) / 7,
                    6 => 0,
                    7 => 255,
                    i => ((6 - i) * x + (i - 1) * y) / 5,
                }) as u8
            }
            _ if !four && sel == 3 => 0,
            _ => 255,
        };
        [r as u8, g as u8, blue as u8, alpha]
    })
}

impl Level {
    pub fn decode(&self, raw: &[u8], fmt: u32) -> Result<Vec<u8>> {
        ensure!(raw.len() == self.length, "Truncated tiled data");
        let (w, h) = (self.width, self.height);
        let block = if self.bc { 4 } else { 1 };
        let (nx, ny) = (w.div_ceil(block), h.div_ceil(block));
        let [tw, th, td] = dimensions(self.pattern);
        let tz = channel(self.z, b'z', self.pattern);
        let columns: Vec<_> = (self.x..self.x + nx)
            .map(|x| (x / tw) * tw * th * td + channel(x, b'x', self.pattern))
            .collect();
        let mut linear = Vec::with_capacity(nx * ny * if self.bc { self.unit } else { 4 });
        for y in self.y..self.y + ny {
            let row = y / th * self.pitch * tw * th * td + channel(y, b'y', self.pattern) + tz;
            for x in &columns {
                let pos = (row + x) * self.unit;
                let data = raw
                    .get(pos..pos + self.unit)
                    .context("Invalid tiled offset")?;
                if self.bc {
                    linear.extend_from_slice(data)
                } else {
                    linear.extend(plain(data, fmt))
                }
            }
        }
        if !self.bc {
            return Ok(linear);
        }
        if matches!(fmt, 71..=78 | 95 | 96) {
            let mut out = vec![0; w * h * 4];
            for (i, b) in linear.chunks_exact(self.unit).enumerate() {
                let colors = if fmt <= 78 {
                    color_block(b, fmt)
                } else {
                    pixels::bc6h_block_half(b.try_into().unwrap(), fmt == 96)
                        .map(|[r, g, b]| [half8(r), half8(g), half8(b), 255])
                };
                for (j, pixel) in colors.iter().enumerate() {
                    let x = i % nx * 4 + j % 4;
                    let y = i / nx * 4 + j / 4;
                    if x < w && y < h {
                        let pos = (y * w + x) * 4;
                        out[pos..pos + 4].copy_from_slice(pixel)
                    }
                }
            }
            return Ok(out);
        }
        let (mode, signed) = pixels::mode_from_dxgi(fmt).context("Unsupported block format")?;
        let mut rgba = pixels::blocks_to_rgba(mode, signed, &linear, nx, ny, w, h)?;
        if fmt == 83 {
            // Match Explorer's BC5 normal preview: invert green and recover Z.
            for p in rgba.as_chunks_mut::<4>().0 {
                let x = p[0] as f32 / 127.5 - 1.;
                let y = p[1] as f32 / 127.5 - 1.;
                p[1] = 255 - p[1];
                p[2] = float8(0.5 + 0.5 * (1. - x * x - y * y).max(0.).sqrt());
            }
        }
        Ok(rgba)
    }
}
