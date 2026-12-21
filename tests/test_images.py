"""Synthetic ZTD and RDS5 samples. No game installation required."""
from pathlib import Path
import struct
import tempfile
from types import SimpleNamespace
import unittest

import numpy as np

from explorer.images import Images


def dictionary_data():
    # Two 64² RGBA layers, each with a 32² mip before its main level.
    hdr = bytearray(256)
    struct.pack_into("<QH6xQH", hdr, 32, 0x50000040, 1, 0x50000048, 1)
    struct.pack_into("<I4xQ", hdr, 64, 42, 0x50000050)
    struct.pack_into("<IH", hdr, 88, 40960, 1)
    struct.pack_into("<Q", hdr, 104, 0x60000000)
    struct.pack_into("<QHHHBBB1xB", hdr, 128, 0x500000D0, 64, 64, 2, 1, 28, 5, 2)
    hdr[216:221] = b"paint"
    return bytes(hdr) + b"".join(bytes([n, 2, 3, 255]) * size
                                 for n, size in [(1, 1024), (2, 4096), (3, 1024), (4, 4096)])


def store_data():
    data = bytearray(768)
    struct.pack_into("<4sI8xQQQ", data, 0, b"RDS5", 3, 1, (1 << 30) | 3, (2 << 30) | 19)
    struct.pack_into("<4sIII", data, 256, b"ETPF", 0, 1, 4)
    struct.pack_into("<4IQ", data, 272, 31 | (31 << 14) | (1 << 28), (1 << 24) | (28 << 3), 1, 0, 42)
    return bytes(data) + bytes([17, 7, 9, 255]) * 1024


class ImageTests(unittest.TestCase):
    def setUp(self):
        self.images = Images(None)

    def test_dictionary_layers_and_mips(self):
        item, = self.images.dictionary(dictionary_data(), 256)
        self.assertEqual((item.name, item.key), ("paint", 42))
        for layer in (0, 1):
            for limit, value in [(64, 2), (32, 1), (12, 1)]:
                image = self.images.read(42, limit, layer)
                self.assertEqual((image.width, image.height, image.layers), (64, 64, 2))
                self.assertEqual(image.rgba.shape, (limit, limit, 4))
                self.assertTrue(image.rgba.flags.c_contiguous)
                np.testing.assert_array_equal(image.rgba[0, 0], [value + layer * 2, 2, 3, 255])
        with self.assertRaises(ValueError):
            self.images.read(42, layer=2)
        with self.assertRaises(ValueError):
            self.images.read(123)

    def test_reject_malformed(self):
        with self.assertRaises(ValueError):
            self.images.dictionary(b"bad", 255)
        self.images.dictionary(dictionary_data()[:-1], 256)
        with self.assertRaises(ValueError):
            self.images.read(42)

    def test_single_channel_height_and_float_formats(self):
        for fmt, sample in [(56, struct.pack("<H", 32768)), (41, struct.pack("<f", .5))]:
            hdr = bytearray(dictionary_data()[:256])
            struct.pack_into("<I", hdr, 88, 4096)
            struct.pack_into("<HHHBBB1xB", hdr, 136, 32, 32, 1, 1, fmt, 5, 1)
            self.images.dictionary(bytes(hdr) + sample * (4096 // len(sample)), 256)
            pixels = self.images.read(42).rgba
            np.testing.assert_array_equal(pixels[20, 10], [128, 128, 128, 255])

    def test_store_scope_and_model_alias(self):
        from blender_tools_vi.textures import Store
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "sample.ttpf"
            path.write_bytes(store_data())
            self.images.textures = SimpleNamespace(aliases={99: 42}, stores=[Store(path)])
            self.images.dictionary(dictionary_data(), 256)
            self.assertEqual(self.images.read(42).source, "Embedded")
            item, = self.images.store(path)
            self.assertEqual(item.key, 42)
            self.assertEqual(self.images.read(42).source, path.name)
            with self.assertRaises(ValueError):
                self.images.read(99)
            self.images.clear()
            np.testing.assert_array_equal(self.images.read(99).rgba[0, 0], [17, 7, 9, 255])
            with self.assertRaisesRegex(ValueError, "000000000000007b"):
                self.images.read(123)
