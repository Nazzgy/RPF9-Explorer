"""Data crossing the worker / UI boundary. Keys are original unsigned IDs."""
from dataclasses import dataclass, field
import numpy as np


@dataclass(frozen=True)
class Texture:
    key: int
    name: str = ""
    roles: tuple[str, ...] = ()


@dataclass
class Mesh:
    vertices: np.ndarray  # contiguous float32 [N, 11] = xyz, normal, UV (V up), colour RGB [0..1]
    faces: np.ndarray  # contiguous uint32 [T, 3]
    diffuse: int | None = None  # original Texture.key, or None
    glass: bool = False


@dataclass
class Model:
    meshes: list[Mesh]
    textures: list[Texture]
    warnings: list[str] = field(default_factory=list)
