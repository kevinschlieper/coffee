"""Build and run the bounded pump-strength state and UART protocol witness."""

from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from tools.native_source import extract_function, read_native_source
from tools.rust_host import rust_link_args


ROOT = Path(__file__).resolve().parents[1]


class PumpStrengthTests(unittest.TestCase):
    def test_flow_settings_admission_is_available_to_c_binding(self):
        # Compile the actual C decoder against the Rust publisher before
        # starting a target build. A scalar callback replaces the source
        # list between reads, exposing any retained list storage.
        source = read_native_source("coffee_uart.c")
        with tempfile.TemporaryDirectory(prefix="coffee-pump-c-admission-") as directory:
            binary = Path(directory) / "admission"
            (Path(directory) / "binding.inc").write_text("\n".join(
                extract_function(source, signature, last=True) for signature in (
                    "static uint32_t shot_uint32(", "static float shot_real(",
                    "static void coffee_uart_flow_curve_parse(",
                    "static bool coffee_uart_flow_learning_parse(",
                    "static mp_obj_t coffee_uart_pump_flow_configure(",
                )), encoding="utf-8")
            compiled = subprocess.run([
                "cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
                "-I", str(ROOT / "firmware/native_transport"), "-I", directory,
                str(ROOT / "tools/native_transport/test_flow_binding.c"),
                *rust_link_args(feature="pump-api-host", discard_unused=True), "-o", str(binary)],
                text=True, capture_output=True)
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            subprocess.run([str(binary)], check=True)

    def test_task_runs_through_interface_changes_calibration_and_recovery(self):
        from tools.check_rust_parity import build_dimmer
        with tempfile.TemporaryDirectory(prefix="coffee-dimmer-") as directory:
            task = Path(directory) / "dimmer"
            build_dimmer(task, ROOT)
            for args in ([], ["lifetime"]):
                subprocess.run([task, *args], check=True, stdout=subprocess.DEVNULL, timeout=30)

    def test_native_override_fences_and_recipe_handoff(self):
        compiler = shutil.which("c++") or shutil.which("g++") or \
            shutil.which("clang++")
        self.assertIsNotNone(compiler)
        with tempfile.TemporaryDirectory(prefix="coffee-pump-strength-") as directory:
            binary = Path(directory) / "pump-strength-test"
            compile_result = subprocess.run([
                compiler, "-std=c++17", "-Wall", "-Wextra", "-Werror",
                "-I", str(ROOT / "firmware" / "native_transport"),
                str(ROOT / "tools" / "native_transport" /
                    "test_pump_strength.cpp"), *rust_link_args(), "-o", str(binary),
            ], cwd=ROOT, text=True, capture_output=True, timeout=120)
            self.assertEqual(compile_result.returncode, 0,
                             compile_result.stdout + compile_result.stderr)
            result = subprocess.run([str(binary)], cwd=ROOT, text=True,
                                    capture_output=True, timeout=30)
            self.assertEqual(result.returncode, 0,
                             result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
