from threading import Event
import time
import unittest
from PySide6.QtWidgets import QApplication
from explorer.widgets import Jobs


class Selection(unittest.TestCase):
    def test_running_stale_selection_cannot_replace_current(self):
        app = QApplication.instance() or QApplication(["jobs", "-platform", "offscreen"])
        jobs = Jobs()
        self.addCleanup(jobs.close)
        ready, resume = Event(), Event()
        selected = []

        def old():
            ready.set()
            resume.wait(2)
            return "old"

        jobs.submit("preview", old, selected.append, selected.append)
        self.assertTrue(ready.wait(1))
        jobs.submit("preview", lambda: "new", selected.append, selected.append)
        resume.set()
        until = time.monotonic() + 2
        while not selected and time.monotonic() < until:
            app.processEvents()
            time.sleep(.005)
        self.assertEqual(selected, ["new"])
