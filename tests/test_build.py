from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from subprocess import CalledProcessError
from build import package


class Packaging(unittest.TestCase):
    def test_interrupted_resource_update_does_not_publish_a_loader_stub(self):
        with tempfile.TemporaryDirectory() as work:
            stage = Path(work)
            target = stage / "dist" / "app.exe"
            def interrupted(*args, **kwargs):
                (stage / target.name).write_bytes(b"partial")
                raise CalledProcessError(1, ["PyInstaller"])
            with patch("build.subprocess.run", side_effect=interrupted):
                with self.assertRaises(CalledProcessError):
                    package([], {}, stage, target)
            self.assertFalse(target.exists())

    def test_publish_success_without_clobbering_an_existing_build(self):
        with tempfile.TemporaryDirectory() as work:
            stage = Path(work)
            target = stage / "dist" / "app.exe"
            (stage / target.name).write_bytes(b"ok")
            with patch("build.subprocess.run"):
                package([], {}, stage, target)
                with self.assertRaises(FileExistsError):
                    package([], {}, stage, target)
            self.assertEqual(target.read_bytes(), b"ok")
