"""Translate primary RAGE drawables into CPU buffers, without importing Blender."""
import re
import struct

import numpy as np
from blender_tools_vi import archive, profiles, vehicle
from blender_tools_vi.geometry import Resource

from .types import Mesh, Model, Texture


# Match the Blender Tools VI material preview. Layer 0 in a vehicle can
# encode a palette coordinate rather than RGB. Keep it inspectable either way.
DIFFUSE = 0xC8E8C282
LAYER_DIFFUSE = 0x346394EA
LAYER = 0x2BB2EDE8
ROLES = {
    DIFFUSE: "Diffuse", LAYER_DIFFUSE: "Layer 0 diffuse", LAYER: "Layer 0 surface",
    0x1E77BF4C: "Bump", 0x641631D7: "Normal", 0x84C69350: "Layer 0 normal",
    0xC6F46E79: "Specular", 0x2C8D7182: "Tint palette",
    0x7D4F12E2: "Layer 1 diffuse", 0x58B6E707: "Layer 1 normal", 0x8E0D63EE: "Emissive",
}
GLASS = {0xFA9CC069, 0x886E660C, 0x4917C9A9, 0x389206D1, 0x31212453, 0xC53BC240}
MASKS = {0xBD71BDBF, 0xFC34F08B, 0x469EBE36}
DATA_ERRORS = (KeyError, ValueError, IndexError, struct.error, OverflowError, OSError)


class PreviewLimitError(ValueError):
    """A per-resource limit cannot be recovered by skipping one drawable."""


def _recipe(raw, virtual, name, lib, textures):
    if lib is None or textures is None or not name.lower().endswith(".zft"):
        return None, ""
    stem = name[:-4].lower()
    digest = int(stem, 16) if re.fullmatch("[a-f0-9]{16}", stem) else archive.name64(stem)
    stem = vehicle.model_name(raw[:virtual], digest)
    if not stem:
        return None, ""
    base = stem.removesuffix("_hi").removesuffix("_mid")
    return vehicle.Vehicle(lib, base, 0, textures), stem[len(base):]


def _mounts(bones):
    """Compose the rest pose as in Blender Tools VI lods.rig (xyzw quaternions)."""
    world, points = [], {}
    for label, parent, translation, rotation, scale in bones:
        norm = np.linalg.norm(rotation)
        if not np.isfinite(norm) or norm < 1e-8:
            raise ValueError("Invalid bone rotation")
        x, y, z, w = np.asarray(rotation) / norm
        cross = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
        local = np.eye(4)
        local[:3, :3] = (np.eye(3) + 2 * (w * cross + cross @ cross)) * scale
        local[:3, 3] = translation
        if 0 <= parent < len(world):
            local = world[parent] @ local
        world.append(local)
        if label in ("wheel_lf", "wheel_rf", "wheel_lr", "wheel_rr", "wheel_lm", "wheel_rm"):
            if not np.isfinite(local).all():
                raise ValueError("Invalid wheel transform")
            points[label] = local[:3, 3]
    return points


def _instance(part, point, width_scale, radius_scale):
    sign = -1 if point[0] > 0 else 1
    scale = np.array([sign * width_scale, sign * radius_scale, radius_scale])
    vertices = part.vertices.copy()
    vertices[:, :3] = vertices[:, :3] * scale + point
    normals = vertices[:, 3:6]
    normals /= scale
    normals /= np.maximum(np.linalg.norm(normals, axis=1, keepdims=True), 1e-8)
    if not np.isfinite(vertices).all():
        raise ValueError("Invalid wheel dimensions")
    return Mesh(vertices, part.faces, part.diffuse, part.glass)


def _wheels(model, links, resource, off, car, suffix, paint):
    points = _mounts(resource.skeleton(off))
    bounds = resource.wheel_bounds({profiles.joaat(key): key for key in points})
    if not bounds:
        return
    for kind in car.wheels:
        try:
            _, raw = car.wheel(kind, suffix)
            wheel = Resource(*raw)
            first = next(wheel.drawables())
            shaders = wheel.shaders(first)
            pieces, bindings = [], {}
            vertices = sum(len(m.vertices) for m in model.meshes)
            triangles = sum(len(m.faces) for m in model.meshes)
            for index, data in wheel.parts(first, 0):
                effect, maps = shaders[index]
                if effect in MASKS:
                    continue
                vertices += len(data[0]) * len(bounds)
                triangles += len(data[1]) * len(bounds)
                if (vertices > 4_000_000 or triangles > 6_000_000 or
                        len(model.meshes) + len(bounds) * (len(pieces) + 1) > 8192):
                    raise PreviewLimitError("Wheel exceeds the preview budget")
                pieces.append(_mesh(data, effect, maps, paint))
                _links(bindings, maps, "Wheel · ")
            if len(links.keys() | bindings.keys()) > 16384:
                raise PreviewLimitError("Too many wheel texture links")
            half = max(np.abs(p.vertices[:, 0]).max() for p in pieces)
            extent = max(np.abs(p.vertices[:, 1:3]).max() for p in pieces)
            if min(half, extent) <= 0:
                raise ValueError("Invalid wheel extent")
            fitted = []
            for key, (width, base) in bounds.items():
                radius = (car.radius or base) * (car.ratio if kind == "rim" else 1)
                fitted.extend(_instance(p, points[key], width / half, radius / extent) for p in pieces)
            model.meshes.extend(fitted)
            for key, roles in bindings.items():
                links.setdefault(key, set()).update(roles)
        except (*DATA_ERRORS, StopIteration):
            model.warnings.append(f"Missing or unsupported {kind}")


def _links(links, maps, prefix=""):
    for parameter, key in maps.items():
        links.setdefault(key, set()).add(prefix + ROLES.get(parameter, f"0x{parameter:08X}"))
    if len(links) > 16384:
        raise PreviewLimitError("Too many texture links")


def _normals(xyz, faces):
    normals = np.zeros_like(xyz)
    a, b, c = xyz[faces].transpose(1, 0, 2)
    cross = np.cross(b - a, c - a)
    for indices in faces.T:
        np.add.at(normals, indices, cross)
    length = np.linalg.norm(normals, axis=1)
    normals[length < 1e-8] = (0, 0, 1)
    return normals / np.where(length < 1e-8, 1, length)[:, None]


def _mesh(data, effect, maps, paint):
    xyz, faces, channels = data
    if not len(faces) or faces.min() < 0 or faces.max() >= len(xyz):
        raise ValueError("Invalid triangle indices")
    vertices = np.empty((len(xyz), 11), dtype=np.float32)
    vertices[:, :3] = xyz
    vertices[:, 3:6] = channels[4] if 4 in channels else _normals(xyz, faces)
    vertices[:, 6:8] = channels.get(28, 0)
    colours = channels.get(24)
    diffuse = maps.get(DIFFUSE)
    if not diffuse and LAYER in maps and paint is not None and colours is not None and colours.shape[1] == 4:
        vertices[:, 8:] = paint[colours[:, 3]]
    else:
        # A vehicle's packed palette coordinates aren't RGB, even on a
        # separately opened wheel without the car's part-colour table.
        if LAYER not in maps:
            diffuse = diffuse or maps.get(LAYER_DIFFUSE)
        vertices[:, 8:] = 1 if diffuse and 28 in channels else (0.50, 0.55, 0.61)
    if not np.isfinite(vertices).all():
        raise ValueError("Invalid vertex attributes")
    return Mesh(vertices, np.ascontiguousarray(faces, dtype=np.uint32),
                diffuse if 28 in channels else None, effect in GLASS)


def decode_model(raw: bytes, virtual: int, name: str, lib=None, textures=None) -> Model:
    """Read slot zero of each drawable. Keep all shader links, even unused ones."""
    if not 0 < virtual < len(raw) <= 512 << 20 or virtual > 64 << 20:
        raise ValueError("Invalid or oversized model pages")
    model = Model([], [])
    try:
        car, suffix = _recipe(raw, virtual, name, lib, textures)
    except DATA_ERRORS:
        model.warnings.append("Vehicle metadata unavailable")
        car = None
    paint = None
    if car and len(car.parts) == 256:
        paint = np.array([p[0][:3] for p in car.parts], dtype=np.float32)

    resource = Resource(raw, virtual)
    links = {}
    mount_drawable = None
    vertices = triangles = 0
    for ordinal, off in enumerate(resource.drawables()):
        if ordinal >= 4096:
            raise ValueError("Too many drawables")
        try:
            shaders = resource.shaders(off)
        except DATA_ERRORS:
            shaders = []
            model.warnings.append(f"Drawable {ordinal + 1} has unsupported materials")
        for _, maps in shaders:
            _links(links, maps)
        try:
            for index, data in resource.parts(off, 0):
                effect, maps = shaders[index] if index < len(shaders) else (0, {})
                if effect in MASKS:  # Transparent game masks occlude the visible surfaces.
                    continue
                vertices += len(data[0])
                triangles += len(data[1])
                if vertices > 4_000_000 or triangles > 6_000_000 or len(model.meshes) >= 8192:
                    raise PreviewLimitError("Model exceeds the preview budget")
                model.meshes.append(_mesh(data, effect, maps, paint))
                if mount_drawable is None:
                    mount_drawable = off
        except PreviewLimitError:
            raise
        except DATA_ERRORS as exc:
            model.warnings.append(f"Drawable {ordinal + 1} incomplete ({exc})")
    if not model.meshes:
        raise ValueError(next(iter(model.warnings), "No supported geometry in this resource"))
    if car and car.wheels:
        try:
            _wheels(model, links, resource, mount_drawable, car, suffix, paint)
        except DATA_ERRORS:
            model.warnings.append("Wheel locations unavailable")
    vocabulary = getattr(lib, "vocabulary", {})
    model.textures = [Texture(key, vocabulary.get(key) or "", tuple(sorted(roles)))
                      for key, roles in links.items()]
    return model
