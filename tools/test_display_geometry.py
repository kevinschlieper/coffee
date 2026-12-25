"""Compile and run the production display-rotation/dimension mapping."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
NATIVE = ROOT / "firmware" / "native_transport"
ROTATION_STATE_SOURCE = ROOT / "tools" / "native_transport" / \
    "test_display_rotation_state.cpp"
sys.path.insert(0, str(ROOT))
from firmware import display_dimensions
from tools.rust_host import rust_link_args


class DisplayGeometryTests(unittest.TestCase):
    def test_driver_dimensions_and_latest_request(self):
        self.assertEqual(display_dimensions.DEFAULT_ROTATION, 1)
        for rotation in range(4):
            self.assertEqual(display_dimensions.dimensions_for_rotation(rotation),
                             (320, 240) if rotation % 2 else (240, 320))
        compiler = os.environ.get("CXX") or shutil.which("c++") or \
            shutil.which("clang++") or shutil.which("g++")
        if compiler is None:
            raise RuntimeError("a C++ compiler is required for display geometry checks")
        with tempfile.TemporaryDirectory(prefix="coffee-display-geometry-") as directory:
            rotation_state_executable = Path(directory) / "test_display_rotation_state"
            rotation_state_built = subprocess.run([
                compiler, "-std=c++11", "-Wall", "-Wextra", "-Werror",
                "-I", str(NATIVE), str(ROTATION_STATE_SOURCE), *rust_link_args(),
                "-o", str(rotation_state_executable)], text=True,
                capture_output=True, check=False)
            if rotation_state_built.returncode != 0:
                raise RuntimeError(rotation_state_built.stdout +
                                   rotation_state_built.stderr)
            rotation_state_completed = subprocess.run(
                [str(rotation_state_executable)], capture_output=True,
                text=True, check=False, timeout=5)
            if rotation_state_completed.returncode != 0:
                raise RuntimeError(rotation_state_completed.stdout +
                                   rotation_state_completed.stderr)


if __name__ == "__main__":
    unittest.main()
