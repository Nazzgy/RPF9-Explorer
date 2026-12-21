"""Hidden integration check for the packaged app using a local compatible installation."""
from pathlib import Path
import math
import json
import sys
import time
from PySide6.QtCore import Qt
from PySide6.QtWidgets import QApplication, QAbstractItemView


def run(window, source, output):
    output = Path(output).resolve()
    source = Path(source).resolve()
    if not source.is_dir() or output.is_relative_to(source):
        raise ValueError("Provide the game root and a new test folder outside the game.")
    output.mkdir(parents=True, exist_ok=False)
    report = {}
    failures = []
    original = sys.excepthook
    sys.excepthook = lambda _, value, tb: failures.append(value)

    def wait(predicate, what):
        end = time.monotonic() + 90
        while True:
            QApplication.processEvents()
            if failures:
                raise failures.pop(0)
            if predicate():
                return
            if time.monotonic() > end:
                raise TimeoutError(what + " / " + window.status.text() + " / " + inspector.message.text())
            time.sleep(.012)

    def select(name, enter=False):
        window.query.setText(name)
        matches = [i for i, row in enumerate(window.files.rows) if row.label == name]
        if not matches:
            raise ValueError("Missing test item " + name)
        index = window.files.index(matches[0], 0)
        window.table.setCurrentIndex(index)
        if enter:
            before = window.listing
            window.activate(index)
            wait(lambda: window.listing is not before, "mount " + name)
        else:
            window.query.clear()
            index = next(i for i, row in enumerate(window.files.rows) if row.label == name)
            target = window.files.index(index, 0)
            window.table.setCurrentIndex(target)
            window.table.scrollTo(target, QAbstractItemView.ScrollHint.PositionAtCenter)
            expected = {"picador_hi.zft": ".zft - Model", "vehicle_common.ztd": ".ztd - Textures"}
            shown = window.files.index(index, 1).data()
            if shown != expected[name] or shown != inspector.kind.text():
                raise ValueError(f"Incorrect file type for {name}: {shown}")
            report.setdefault("file_types", []).append(shown)

    def capture(name):
        QApplication.processEvents()
        if not window.grab().save(str(output / (name + ".png"))):
            raise OSError("Could not save screenshot")

    inspector = window.inspector
    try:
        window.setAttribute(Qt.WA_DontShowOnScreen)
        window.resize(1460, 900)
        window.show()
        capture("welcome")
        window.load(source)
        wait(lambda: window.catalog is not None, "scan game")
        report["archives"] = len(window.catalog.archives)
        select("common.rpf", True)
        window.query.setText("visualsettings.dat")
        if window.files.index(0, 1).data() != ".dat - Config":
            raise ValueError("Missing configuration label for visualsettings.dat")
        report["file_types"] = [".dat - Config"]
        window.up.click()
        wait(lambda: not window.listing.location, "return to root")
        select("levels.rpf", True)
        select("vehicles_cars_pickup.rpf", True)
        select("picador_hi.zft")
        wait(lambda: inspector.model is not None and not inspector.maps and inspector.busy_key is None, "model")
        view = inspector.viewport
        frame = view.grabFramebuffer()
        if frame.isNull() or view.message.text() or not view.images:
            raise ValueError("3D preview failed. " + view.message.text())
        report.update(triangles=sum(len(m.faces) for m in inspector.model.meshes),
                      links=len(inspector.links.rows), mapped=len(view.images))
        if not report["links"] or not report["triangles"]:
            raise ValueError("Empty model preview")
        frame.save(str(output / "mesh.png"))
        camera = view.camera
        size = frame.width(), frame.height()
        def pixel_scale():
            return math.hypot(*camera.matrix(*size)[0, :3]) * size[0] / 2

        initial = pixel_scale()
        camera.orbit(135, 32)
        if view.grabFramebuffer() == frame or not math.isclose(pixel_scale(), initial):
            raise ValueError("Orbit did not rotate the model at fixed scale")
        camera.zoom(2)
        zoomed = pixel_scale()
        camera.orbit(-240, -100)
        if zoomed <= initial or not math.isclose(pixel_scale(), zoomed):
            raise ValueError("Manual zoom did not survive orbit")
        view.reset_view()
        if not math.isclose(pixel_scale(), initial):
            raise ValueError("Reset did not restore the initial zoom")
        report["stable_orbit"] = True
        view.set_textured(False)
        if view.grabFramebuffer() == frame:
            raise ValueError("Enabling colour maps did not change the rendered model")
        view.set_textured(True)
        wait(lambda: not inspector.pending and not inspector.deferred.isActive()
             and inspector.busy_key is None, "visible thumbnails")
        report["thumbnails"] = len(inspector.links.icons)
        if report["thumbnails"] < 6:
            raise ValueError("Gallery did not load visible textures")
        capture("model")
        ix = max((i for i, link in enumerate(inspector.links.rows) if link.key in view.images),
                 key=lambda i: view.images[inspector.links.rows[i].key].size)
        inspector.grid.setCurrentIndex(inspector.links.index(ix))
        wait(lambda: inspector.pages.currentWidget() is inspector.picture, "texture link")
        report["texture"] = inspector.details.text()
        capture("link")
        inspector.back.click()
        if inspector.pages.currentWidget() is not view:
            raise ValueError("Model did not survive opening its texture")
        from .catalog import STORE_ROOT
        window.tree.itemClicked.emit(window.nodes[(STORE_ROOT,)], 0)
        wait(lambda: window.listing.location == (STORE_ROOT,), "texture stores")
        report["stores"] = len(window.listing.files)
        window.query.setText("ttdb_graphics.ttpf")
        window.table.setCurrentIndex(window.files.index(0, 0))
        wait(lambda: inspector.pages.currentWidget() is inspector.picture, "texture store")
        report["store_entries"] = len(inspector.links.rows)
        window.backward.click()
        wait(lambda: len(window.listing.location) == 2, "return to archive")
        window.backward.click()
        wait(lambda: len(window.listing.location) == 1, "back")
        window.forward.click()
        wait(lambda: len(window.listing.location) == 2, "forward")
        previous = window.catalog
        window.load(source / "textures.rpf")
        wait(lambda: window.catalog is not previous, "single RPF")
        select("vehicle_common.rpf", True)
        select("vehicle_common.ztd")
        wait(lambda: inspector.pages.currentWidget() is inspector.picture, "ZTD")
        report["embedded"] = inspector.texture.name
        if inspector.layer.maximum() != 2:
            raise ValueError("Expected both texture layers")
        inspector.layer.setValue(2)
        wait(lambda: inspector.pages.currentWidget() is inspector.picture, "layer two")
        capture("dictionary")
        report["ok"] = True
    except Exception as exc:
        report["error"] = str(exc)
        capture("failure")
        raise
    finally:
        sys.excepthook = original
        window.close()
        with (output / "result.json").open("x", encoding="utf-8") as file:
            json.dump(report, file, indent=2)
