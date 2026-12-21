"""Read one selected dictionary, store or linked model texture at a time."""
from dataclasses import dataclass
from functools import cached_property
from pathlib import Path
import struct
import zlib

import numpy as np
from blender_tools_vi import geometry, textures as codec

from .types import Texture


FORMATS = {
    10: "RGBA16F", 11: "RGBA16", 28: "RGBA8", 29: "RGBA8 sRGB",
    41: "R32F", 54: "R16F", 56: "R16 UNORM",
    61: "R8", 65: "A8", 71: "BC1", 72: "BC1 sRGB", 74: "BC2", 75: "BC2 sRGB",
    77: "BC3", 78: "BC3 sRGB", 80: "BC4", 83: "BC5", 87: "BGRA8", 91: "BGRA8 sRGB",
    95: "BC6H", 96: "BC6H signed", 98: "BC7", 99: "BC7 sRGB",
}


@dataclass
class ImageData:
    rgba: np.ndarray
    width: int
    height: int
    layers: int
    format: str
    source: str


def _mip(width, height, count, limit):
    if min(width, height, count, limit) < 1:
        raise ValueError("Invalid texture dimensions or mip count")
    level = 0
    while level + 1 < count and (max(width, height) >> level) > limit:
        level += 1
    if max(1, width >> level) * max(1, height >> level) > 4096**2:
        raise ValueError("Texture has no mip small enough for preview")
    return level


def _preview(pixels, limit, width, height, layers, fmt, source):
    h, w = pixels.shape[:2]
    if max(w, h) > limit:
        scale = limit / max(w, h)
        y = np.arange(max(1, round(h * scale))) * scale**-1
        x = np.arange(max(1, round(w * scale))) * scale**-1
        pixels = pixels[y.astype(int)[:, None], x.astype(int)]
    if pixels.dtype != np.uint8:
        pixels = np.rint(np.nan_to_num(pixels).clip(0, 1) * 255).astype(np.uint8)
    return ImageData(np.ascontiguousarray(pixels), width, height, layers,
                     FORMATS.get(fmt, f"DXGI {fmt}"), source)


def _embedded(resource, address, limit, layer):
    data = resource.data
    w, h, depth, kind, fmt, mode, count = struct.unpack_from("<HHHBBB1xB", data, address + 56)
    if mode != 5 or fmt not in FORMATS:
        raise ValueError(f"Unsupported embedded texture layout {mode}, DXGI {fmt}")
    if not 0 <= layer < depth:
        raise ValueError("Invalid texture layer")
    level = _mip(w, h, count, limit)
    pos = resource.ptr(address + 24, True)
    size = resource.u(address + 8) * resource.u(address + 12, "H")
    if size < 1 or pos + size > len(data):
        raise ValueError("Truncated embedded texture")
    if kind == 3:
        if count != 1 or fmt not in (10, 54):
            raise ValueError(f"Unsupported volume format {fmt}")
        raw = memoryview(data)[pos:pos + size]
        pixels = codec.plain(codec.volume(raw, w, h, depth, codec.PLAIN[fmt], layer), fmt)
    elif kind == 1:
        # S4K tile order depends on bytes per texel. R16 UNORM shares the
        # R16F layout, and R32F shares the RGBA8 layout, but not their values.
        layout_fmt = {56: 54, 41: 28}.get(fmt, fmt)
        levels, stride = codec.layout(w, h, layout_fmt, 1, count, 0)
        if stride * depth != size:
            raise ValueError("Inconsistent embedded texture size")
        mw, mh, x, y, unit, ox, oy, length, offset = levels[level]
        # Embedded arrays keep all mips for one layer contiguous, unlike TTPF.
        start = pos + layer * stride + offset
        raw = memoryview(data)[start:start + length]
        tiled = codec.untile(raw, x, y, unit, 1, ox, oy)
        if fmt in codec.BC:
            blocks = codec.blocks.decode(tiled.reshape(-1, unit), fmt)
            pixels = blocks.reshape(y, x, 4, 4, 4).transpose(0, 2, 1, 3, 4)
            pixels = pixels.reshape(y * 4, x * 4, 4)[:mh, :mw]
        elif fmt in (41, 56):
            gray = tiled.view("<f4" if fmt == 41 else "<u2")
            if fmt == 56:
                gray = gray.astype(np.float32) / 65535
            pixels = np.ones((mh, mw, 4), dtype=np.float32)
            pixels[:, :, :3] = gray
        else:
            pixels = codec.plain(tiled, fmt)
    else:
        raise ValueError(f"Unsupported embedded texture type {kind}")
    return _preview(pixels, limit, w, h, depth, fmt, "Embedded")


class Images:
    def __init__(self, lib):
        self.lib = lib
        self.clear()

    @cached_property
    def textures(self):
        return codec.Textures(self.lib)

    def clear(self):
        self._resource = None
        self._addresses = {}
        self._store = None

    def dictionary(self, raw: bytes, virtual: int) -> list[Texture]:
        self.clear()
        if not 64 <= virtual <= len(raw):
            raise ValueError("Truncated texture dictionary")
        resource = geometry.Resource(raw, virtual)
        count = resource.u(56, "H")
        if count != resource.u(40, "H"):
            raise ValueError("Mismatched texture dictionary tables")
        self._resource = resource
        if not count:
            return []
        base = resource.ptr(32)
        if base + count * 4 > virtual:
            raise ValueError("Truncated texture name hashes")
        items = []
        for i, address in enumerate(resource.pointers(48, count)):
            if address + 67 > virtual:
                raise ValueError("Truncated texture descriptor")
            key = resource.u(base + i * 4)
            if key in self._addresses:
                raise ValueError("Duplicate texture dictionary key")
            name = ""
            if resource.u(address + 48, "Q"):
                pos = resource.ptr(address + 48) + 8
                end = raw.find(b"\0", pos, min(pos + 1024, virtual))
                if end > pos:
                    name = raw[pos:end].decode("utf-8", "replace")
            self._addresses[key] = address
            items.append(Texture(key, name or f"{key:08x}"))
        return items

    def store(self, path: Path) -> list[Texture]:
        self.clear()
        self._store = codec.Store(path)
        return [Texture(int(k), f"{int(k):016x}") for k in self._store.hashes]

    def read(self, key: int, limit: int = 2048, layer: int = 0) -> ImageData:
        missing = f"Texture {key:016x} was not found"
        if self._resource is not None:
            if key not in self._addresses:
                raise ValueError(missing)
            return _embedded(self._resource, self._addresses[key], limit, layer)
        if self._store is not None:
            stores = (self._store,)
        else:
            key = self.textures.aliases.get(key, key)
            stores = self.textures.stores
        error = None
        for store in stores:
            i = int(store.hashes.searchsorted(np.uint64(key)))
            if i == len(store.hashes) or int(store.hashes[i]) != key:
                continue
            a, b = map(int, store.rows[i, :2])
            w, h = (a & 16383) + 1, (a >> 14 & 16383) + 1
            depth, fmt = (b >> 10 & 2047) + 1, b >> 3 & 127
            try:
                level = _mip(w, h, max(1, (a >> 28) + (b & 7)), limit)
                pixels = store.pixels(key, level, layer)
                return _preview(pixels, limit, w, h, depth, fmt, store.path.name)
            except (ValueError, TypeError, IndexError, OSError, zlib.error, struct.error) as exc:
                # The same texture may be present in more than one store.
                error = exc
        if error is not None:
            raise ValueError(f"Cannot decode texture {key:016x}: {error}") from error
        raise ValueError(missing)
