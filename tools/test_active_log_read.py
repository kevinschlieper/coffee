"""Execute the production active-capture sync/read path against a FATFS-like fixture."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from tools.rust_host import rust_link_args


ROOT = Path(__file__).resolve().parents[1]
CORE_DIR = ROOT / "firmware/native_transport"


class ActiveLogReadTests(unittest.TestCase):
    def test_sync_refresh_and_incremental_active_ranges(self):
        witness = ROOT / "tools/native_transport/test_active_log_read.cpp"
        compiler = shutil.which("c++") or shutil.which("clang++")
        self.assertIsNotNone(compiler, "a C++ compiler is required for native witnesses")
        with tempfile.TemporaryDirectory(prefix="coffee-active-log-witness-") as directory:
            path = Path(directory)
            binary = path / "test-active-log-read"
            built = subprocess.run([
                compiler, "-std=c++17", "-Wall", "-Wextra", "-Werror",
                "-I", str(CORE_DIR), str(witness),
                *rust_link_args(feature="logs-host", discard_unused=True), "-o", str(binary)],
                capture_output=True, text=True, check=False)
            self.assertEqual(built.returncode, 0, built.stderr)
            completed = subprocess.run([str(binary)], capture_output=True,
                                       text=True, check=False, timeout=10)
            self.assertEqual(completed.returncode, 0, completed.stderr)
            self.assertIn("PASS active log read barrier", completed.stdout)


if __name__ == "__main__":
    unittest.main()
