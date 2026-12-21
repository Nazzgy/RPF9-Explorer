"""Start RPF9 Explorer from source or from its single-file bundle."""
import os
from pathlib import Path
import sys


HERE = Path(__file__).resolve().parent
READER = Path(os.environ.get("BLENDER_TOOLS_VI", HERE.parent / "Blender Tools VI"))
if not getattr(sys, "frozen", False):
    sys.path.insert(0, str(READER))


def main():
    from PySide6.QtGui import QSurfaceFormat
    from PySide6.QtWidgets import QApplication
    from explorer.style import THEME
    from explorer.window import Window

    fmt = QSurfaceFormat()
    fmt.setVersion(3, 3)
    fmt.setProfile(QSurfaceFormat.CoreProfile)
    fmt.setDepthBufferSize(24)
    fmt.setSamples(4)
    QSurfaceFormat.setDefaultFormat(fmt)
    app = QApplication([sys.argv[0]])
    app.setApplicationName("RPF9 Explorer")
    app.setStyle("Fusion")
    app.setStyleSheet(THEME)
    names = HERE / "vocabulary.txt"
    cache = HERE / "names.bin"
    if not getattr(sys, "frozen", False):
        names = Path(os.environ.get("RPF9_VOCABULARY", names))
        cache = HERE / "build" / "names.bin"
    window = Window(names if names.is_file() else None, cache if cache.is_file() else None)
    if len(sys.argv) == 4 and sys.argv[1] == "--smoke":
        from explorer.smoke import run
        run(window, *sys.argv[2:])
        return 0
    window.show()
    if len(sys.argv) == 2:
        window.load(Path(sys.argv[1]))
    return app.exec()


if __name__ == "__main__":
    sys.exit(main())
