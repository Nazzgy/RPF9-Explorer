"""Read-only archive mounts. Names affect display only, never payload selection."""
from dataclasses import dataclass, field, replace
from pathlib import Path
import struct
import zlib

from blender_tools_vi import archive, rpf, vocabulary

MODELS = {"zft", "zdr", "zdd"}
PICTURES = {"ztd", "ttpf"}
STORES = "Texture stores"
FILE_CATEGORIES = {
    **dict.fromkeys(MODELS, "Model"),
    **dict.fromkeys(PICTURES, "Textures"),
    **dict.fromkeys(("ini", "cfg", "conf", "config", "toml"), "Config"),
    **dict.fromkeys(("zmt", "meta", "ztdup"), "Metadata"),
    **dict.fromkeys(("zbdr", "zbdd", "zbft"), "Ray tracing"),
    **dict.fromkeys(("dat", "zdatb", "xml", "json"), "Data"),
    "rpf": "Archive", "zbn": "Collision", "zvert": "Vertices",
    "txt": "Text", "list": "List", "bk2": "Video", "awc": "Audio",
    "fxdb": "Shaders", "d3d12pipelinecache": "Shader cache",
}


def human_size(size):
    for unit in ("B", "KiB", "MiB", "GiB", "TiB"):
        if size < 1024 or unit == "TiB":
            return f"{size:,} B" if unit == "B" else f"{size:,.1f} {unit}"
        size /= 1024


@dataclass(frozen=True)
class Item:
    name: str
    kind: str
    size: int = 0
    path: Path | None = None
    start: int = 0
    record: archive.Record | None = field(default=None, repr=False)

    @property
    def key(self):
        return f"{self.record.key:016x}" if self.record else ""

    @property
    def container(self):
        return self.kind in ("folder", "rpf", "stores")

    @property
    def label(self):
        return self.name.rsplit("/", 1)[-1]

    @property
    def type_parts(self):
        if self.kind == "folder":
            return "Folder", ""
        # Some RPF9 records only carry a format in the resolved file name.
        # Keep that inference separate from the record kind used for reading.
        name = self.label.casefold()
        stem, dot, suffix = name.rpartition(".")
        kind = self.kind.casefold() or (suffix if dot else "")
        category = FILE_CATEGORIES.get(kind, "Other")
        if kind in {"zmt", "meta", "xml", "json", "dat"} and (
            stem in {"handlinginfo", "vehiclehandling", "vehicleinfo", "assetlods"}
            or any(word in stem for word in ("config", "settings", "tunables", "tuneables"))
        ):
            category = "Config"
        return category, kind

    @property
    def type_label(self):
        category, kind = self.type_parts
        return f".{kind} - {category}" if kind else category


STORE_ROOT = Item(STORES, "stores")


def find_game(source, hint=None):
    """Prefer the selected installation over any previous root."""
    source = source.resolve()
    choices = [source] if source.is_dir() else [*source.parents, hint]
    return next((p for p in choices if p and any(p.glob("game_*_master.exe"))), None)


def open_archive(path):
    with path.open("rb") as stream:
        header = stream.read(64)
    if len(header) != 64 or header[:4] != b"9FPR":
        raise ValueError(f"{path.name} is not a valid RPF9 archive.")
    return Item(path.name, "rpf", path.stat().st_size, path)


class Listing:
    """Virtual folders from verified labels, plus a flat view for filtering."""

    def __init__(self, location, rows):
        self.location = location
        folders = []
        for parent in reversed(location):
            if parent.kind != "folder":
                break
            folders.append(parent.name)
        prefix = "/".join(reversed(folders)) + "/" if folders else ""
        self.files = []
        self.items = []
        seen = set()
        for row in rows:
            if not row.name.startswith(prefix):
                continue
            if prefix:
                row = replace(row, name=row.name[len(prefix):])
            self.files.append(row)
            name, sep, _ = row.name.partition("/")
            if not sep:
                self.items.append(row)
            elif name not in seen:
                self.items.append(Item(name, "folder"))
                seen.add(name)

    def filter(self, term):
        term = term.strip().casefold()
        if not term:
            return self.items
        return [r for r in self.files if term in r.name.casefold() or term in r.key]


class Catalog:
    def __init__(self, root, archives):
        self.lib = archive.Library(root)
        self.root = self.lib.root
        self.archives = archives
        self.notice = ""
        self._images = None
        self._last = None

    @classmethod
    def open(cls, source, root, names=None, cache=None):
        single = source.is_file()
        if single:
            archives = [open_archive(source)]
        else:
            archives = [Item(p.relative_to(root).as_posix(), "rpf", p.stat().st_size, p)
                        for p in rpf.discover(root)]
        if not archives:
            raise ValueError("No RPF9 archives found in this folder.")
        self = cls(root, archives)
        if names:
            try:
                self.lib.vocabulary = vocabulary.load(names, cache)
            except (ValueError, OSError):
                self.notice = "Name dictionary unavailable. Using built-in names."
        try:
            self.lib.vehicles()
        except (ValueError, KeyError, OSError, IndexError, struct.error, zlib.error):
            # A detached archive can be valid even without vehicle metadata.
            self.notice = "Vehicle metadata unavailable."
        return self, self.listing(tuple(archives) if single else ())

    @property
    def images(self):
        if self._images is None:
            from .images import Images
            self._images = Images(self.lib)
        return self._images

    def _entries(self, item):
        if item.kind == "stores":
            return [Item(s.path.relative_to(self.root).as_posix(), "ttpf",
                         s.path.stat().st_size, s.path) for s in self.images.textures.stores]
        path, start, size = item.path, item.start, item.size
        rec = item.record
        if rec:
            if rec.size > rec.stored or rec.chunks or rec.cipher or rec.deflated:
                raise ValueError("This nested archive cannot be mounted directly.")
            start += rec.offset
        if size < 64 or start < 0 or start + size > path.stat().st_size:
            raise ValueError("Invalid archive extent.")
        return [Item(self.lib.label(r), r.kind, r.size, path, start, r)
                for r in self.lib.index(path, start, size)]

    def listing(self, location):
        if len(location) > 96:
            raise ValueError("Too many nested folders.")
        mount = next((p for p in reversed(location) if p.kind != "folder"), None)
        if mount is None:
            rows = self.archives
        elif self._last and self._last[0] == mount:
            rows = self._last[1]
        else:
            rows = self._entries(mount)
            self._last = mount, rows
        return Listing(location, rows)

    def read(self, row):
        if row.record is None or row.kind not in MODELS | {"ztd"}:
            raise ValueError("This item has no preview.")
        return archive.payload(self.root, row.path, row.start, row.record), row.record.virtual

    def preview(self, row):
        from .model import decode_model
        self.images.clear()
        if row.kind == "ttpf":
            return self.images.store(row.path)
        raw, virtual = self.read(row)
        if row.kind == "ztd":
            return self.images.dictionary(raw, virtual)
        return decode_model(raw, virtual, row.label, self.lib, self.images.textures)
