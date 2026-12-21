from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from blender_tools_vi.archive import Record
from explorer.catalog import Catalog, Item, Listing, find_game, open_archive, human_size


def record(key, kind="rpf", offset=256):
    return Record(key, kind, offset, 512, 512, 0, (), b"", False)


class Navigation(unittest.TestCase):
    def test_type_describes_content_and_keeps_format(self):
        examples = [
            ("car.zft", "zft", ".zft - Model"),
            ("settings.zdr", "zdr", ".zdr - Model"),
            ("props.zdd", "zdd", ".zdd - Model"),
            ("diff.ztd", "ztd", ".ztd - Textures"),
            ("pack/data/a.ttpf", "ttpf", ".ttpf - Textures"),
            ("data/STs_Config.XML", "", ".xml - Config"),
            ("data/visualsettings.dat", "", ".dat - Config"),
            ("data/vehiclehandling.zmt", "zmt", ".zmt - Config"),
            ("data/gameshapesettings.meta", "", ".meta - Config"),
            ("data/vehiclecontent.zmt", "zmt", ".zmt - Metadata"),
            ("config.rpf", "rpf", ".rpf - Archive"),
            ("config.xml", "folder", "Folder"),
            ("install.dat", "", ".dat - Data"),
            ("0123456789abcdef", "", "Other"),
            ("0123456789abcdef.type25", "type25", ".type25 - Other"),
        ]
        for name, kind, expected in examples:
            with self.subTest(name=name):
                self.assertEqual(Item(name, kind).type_label, expected)

    def test_type_column_sorts_by_displayed_category(self):
        from PySide6.QtCore import Qt
        from explorer.widgets import Files
        table = Files()
        table.set_rows([Item("car.zft", "zft"), Item("ui.ztd", "ztd"),
                        Item("archive.rpf", "rpf"), Item("graphics.ini", "")])
        table.sort(1, Qt.AscendingOrder)
        self.assertEqual([table.index(i, 1).data() for i in range(4)],
                         [".rpf - Archive", ".ini - Config", ".zft - Model", ".ztd - Textures"])

    def test_virtual_folders_and_filter_keep_exact_identity(self):
        rows = [Item("cars/a.zft", "zft", 54, record=record(12, "zft")),
                Item("cars/b.zdr", "zdr", 56, record=record(12, "zdr")),
                Item("vehicles/other/c.zft", "zft", 5), Item("root.zmt", "zmt", 8)]
        listing = Listing((), rows)
        self.assertEqual([x.name for x in listing.items], ["cars", "vehicles", "root.zmt"])
        self.assertEqual(listing.filter("000000000000000c"), rows[:2])
        self.assertEqual(listing.filter("A.ZFT"), rows[:1])
        nested = Listing((listing.items[0],), rows)
        self.assertEqual([x.name for x in nested.items], ["a.zft", "b.zdr"])
        self.assertIs(nested.items[1].record, rows[1].record)
        self.assertFalse(nested.filter("c.zft"))

    def test_mount_by_offset_not_name(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            path = root / "outer.rpf"
            path.write_bytes(b"9FPR" + bytes(2044))
            top = open_archive(path)
            catalog = Catalog(root, [top])
            hidden = record(0xbad)
            child = record(31, "zdr", 0)
            with patch.object(catalog.lib, "index", side_effect=[[hidden], [child]]) as index:
                sub = catalog.listing((top,)).items[0]
                self.assertEqual(sub.name, "0000000000000bad.rpf")
                catalog.lib.names[hidden.key] = "changed/nested"
                file = catalog.listing((top, sub)).items[0]
                index.assert_called_with(path, 256, 512)
                self.assertEqual(file.key, "000000000000001f")
                with patch("explorer.catalog.archive.payload", return_value=b"abc") as payload:
                    self.assertEqual(catalog.read(file), (b"abc", 0))
                    payload.assert_called_once_with(root, path, 256, child)
            self.assertEqual(path.read_bytes(), b"9FPR" + bytes(2044))

    def test_detached_archive_and_original_game(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            game = root / "game"
            pack = game / "pack"
            pack.mkdir(parents=True)
            (game / "game_test_master.exe").touch()
            self.assertEqual(find_game(pack / "nested.rpf"), game)
            self.assertIsNone(find_game(root / "detached.rpf"))
            self.assertEqual(find_game(root / "detached.rpf", game), game)
            bad = root / "bad.rpf"
            bad.write_bytes(b"7FPR" + bytes(60))
            with self.assertRaisesRegex(ValueError, "RPF9"):
                open_archive(bad)

    def test_size_boundaries(self):
        self.assertEqual(human_size(1023), "1,023 B")
        self.assertEqual(human_size(1024), "1.0 KiB")
        self.assertEqual(human_size(3 << 30), "3.0 GiB")
