"""Build a self-contained executable without changing a previous build."""
from argparse import ArgumentParser
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from launch import HERE, READER


def package(options, env, stage, target):
    # Windows may temporarily lock a loader between icon and manifest updates.
    # Only a successfully finished PyInstaller run can publish its executable.
    subprocess.run([sys.executable, "-B", "-m", "PyInstaller", "--distpath", str(stage),
                    *options, str(HERE / "launch.py")], cwd=HERE, env=env, check=True)
    target.parent.mkdir(parents=True, exist_ok=True)
    with (stage / target.name).open("rb") as source, target.open("xb") as output:
        try:
            shutil.copyfileobj(source, output, length=1 << 20)
            output.flush()
        except BaseException:
            output.close()
            target.unlink(missing_ok=True)
            raise


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--vocabulary", type=Path, help="Local vocabulary.txt for a private build")
    parser.add_argument("--out", type=Path, default=HERE / "dist")
    args = parser.parse_args()
    out = args.out.resolve()
    name = "RPF9 Explorer"
    target = out / (name + ".exe")
    if target.exists():
        parser.error(f"{target} already exists. Choose a new --out directory.")
    if not (READER / "blender_tools_vi" / "archive.py").is_file():
        parser.error("Set BLENDER_TOOLS_VI to the Blender Tools VI checkout.")
    env = dict(os.environ, PYTHONPATH=str(READER), PYTHONDONTWRITEBYTECODE="1")
    subprocess.run([sys.executable, "-B", "-m", "unittest", "discover", "-s", "tests", "-v"],
                   cwd=HERE, env=env, check=True)

    from PySide6.QtWidgets import QApplication
    from explorer.style import icon
    build = HERE / "build"
    build.mkdir(exist_ok=True)
    stage = Path(tempfile.mkdtemp(prefix="bundle-", dir=build))
    app = QApplication([])
    logo = stage / "logo.ico"
    if not icon("logo", "", 256).pixmap(256, 256).save(str(logo)):
        raise ValueError("Could not encode application icon")
    options = [
        "--onefile", "--windowed", "--noupx", "--name", name,
        "--icon", str(logo), "--workpath", str(stage), "--specpath", str(stage),
        "--paths", str(READER),
        "--hidden-import", "_moderngl", "--hidden-import", "glcontext.wgl",
        "--add-data", f"{READER / 'blender_tools_vi/bcpack/notices.py'}:licenses/bcpack",
        "--add-data", f"{READER / 'LICENSE'}:licenses/blender-tools-vi",
        "--add-data", f"{HERE / 'NOTICES.md'}:.",
        "--exclude-module", "tkinter", "--exclude-module", "unittest",
    ]
    if args.vocabulary:
        from blender_tools_vi import vocabulary
        text = stage / "vocabulary.txt"
        cache = stage / "names.bin"
        shutil.copyfile(args.vocabulary, text)
        index = vocabulary.load(text, cache)
        print(f"Private local build with {len(index):,} verified name candidates")
        options.extend(["--add-data", f"{text}:.", "--add-data", f"{cache}:."])
    package(options, env, stage, target)
    print(f"{target} ({target.stat().st_size / (1 << 20):.1f} MiB)")


if __name__ == "__main__":
    main()
