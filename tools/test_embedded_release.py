"""Run production VM bindings and the frozen decoder in pinned MicroPython.

COFFEE_MICROPYTHON_DIR=/path/to/micropython python -m unittest \
    tools.test_embedded_release
"""
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from tools import build_release_bundle as builder, release_payload
from tools.rust_host import rust_link_args


ROOT = Path(__file__).resolve().parents[1]


@unittest.skipUnless(os.environ.get("COFFEE_MICROPYTHON_DIR"),
                     "set COFFEE_MICROPYTHON_DIR to the pinned MicroPython checkout")
class EmbeddedReleaseTests(unittest.TestCase):
    def test_vm_bindings_and_embedded_release(self):
        micropython = Path(os.environ["COFFEE_MICROPYTHON_DIR"]).resolve()
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            module = root / "modules" / "release"
            module.mkdir(parents=True)
            native = ROOT / "firmware" / "native_transport"
            files = builder.release_sources(ROOT)
            files["controller/sample.bin"] = b"\x7f\0binary\xff\0"
            packed = builder.embedded_sources(files)
            payload, release_id, _ = release_payload.build_payload(packed)
            (module / "payload.c").write_text(
                release_payload.render_c_source(payload, release_id) +
                'const char coffee_firmware_version[] = "test";\n'
                'const char coffee_firmware_version_marker[] = '
                '"COFFEE_FIRMWARE_VERSION:test";\n')
            # The warmed pinned checkout may include Coffee's ESP startup
            # instrumentation. It has no hardware/RTC owner in the Unix port.
            (module / "host_diagnostics.c").write_text(
                '#include <stdbool.h>\n'
                'bool coffee_startup_diagnostics_compile_enter(const char *p) '
                '{ (void)p; return false; }\n'
                'void coffee_startup_diagnostics_compile_return(const char *p) '
                '{ (void)p; }\n')
            (module / "micropython.mk").write_text(
                'SRC_USERMOD_C += %s/embedded_bindings.c\n'
                'SRC_USERMOD_C += %s/coffee_release.c\n'
                'SRC_USERMOD_LIB_C += $(USERMOD_DIR)/payload.c\n'
                'SRC_USERMOD_LIB_C += $(USERMOD_DIR)/host_diagnostics.c\n'
                'CFLAGS_USERMOD += -I%s\n' % (ROOT / "tools/native_transport", native, native))
            manifest = root / "manifest.py"
            manifest.write_text('freeze_as_mpy(%r, "release_assets.py")\n' %
                                str(ROOT / "firmware"))
            build = root / "build"
            command = ["make", "-C", str(micropython / "ports" / "unix"),
                "-j4", "BUILD=" + str(build), "VARIANT=standard",
                # The shared display records include forward typedefs
                # repeated in their C11 definitions.
                "CFLAGS_EXTRA=-std=gnu11",
                "USER_C_MODULES=" + str(root / "modules"),
                "LDFLAGS_EXTRA=" + " ".join(rust_link_args(feature="scale-host,screen-host,workspace-host,brew-host,logs-host", discard_unused=True)),
                "FROZEN_MANIFEST=" + str(manifest),
                "MICROPY_PY_BTREE=0", "MICROPY_PY_FFI=0", "MICROPY_PY_SSL=0"]
            compiled = subprocess.run(command, capture_output=True, text=True,
                                      timeout=300)
            self.assertEqual(compiled.returncode, 0,
                             compiled.stdout[-5000:] + compiled.stderr[-5000:])
            # Verify every generated index entry against its original bytes,
            # including compressed source, empty EOF reads and binary data.
            expected = {name: (len(data), hashlib.sha256(data).hexdigest())
                        for name, data in packed.items()}
            guest = root / "check.py"
            guest.write_text('''import sys, hashlib, binascii
sys.path.insert(0, ".frozen")
import coffee_release, release_assets
import coffee_vm_test as native, gc
# Use the production binding to cross the GIL boundary on publish and
# service, and verify the same receipt ledger on retry and conflict.
# The optional role accepts only an actual bool. All well-formed calls
# reach the real owner's attachment check. No UART workers have started.
opening = ("guest", "unix", "a" * 64, 1000)
for role in ((), (False,), (True,)):
    try:
        native.control_open(*(opening + role))
        raise AssertionError("an unattached VM opened a control session")
    except RuntimeError as err:
        assert "running" in str(err)
for invalid in (opening[:3], opening + (True, False),
                opening + (1,), opening + (0,), opening + (None,)):
    try:
        native.control_open(*invalid)
        raise AssertionError("invalid control role or arity was accepted")
    except TypeError:
        pass
assert native.admit_control()
descriptor = bytes((3, 16, 0, 1, 2, 255, 136, 19, 0, 0, 0, 255, 0))
plan = b"CCP1" + bytes((1,)) + descriptor + bytes(2)
claim = b"CSG1" + bytes((1, 7, 0, 0, 0, 100, 0, 0, 0, 1)) + descriptor + bytes((0, 1, 0, 0))
for call, args in (
    (native.control_publish, ("guest", 0, 1, plan[:-1])),
    (native.control_service, ("guest", 1, claim[:-1])),
):
    try:
        call(*args)
        raise AssertionError("truncated control bytes were accepted")
    except ValueError:
        pass
first = native.control_publish("guest", 0, 1, plan)
assert first["state"] == "accepted" and first["generation"] == 1
assert native.control_publish("guest", 0, 1, plan)["duplicate"]
try:
    native.control_publish("guest", 1, 1, plan)
    raise AssertionError("a retry changed the expected generation")
except ValueError:
    pass
del plan
gc.collect()
assert native.control_status("guest")["directions"]["lcc_to_gicar"]["enabled"]
assert native.control_renew("guest", 2, 2000)["state"] == "accepted"
frame = bytearray((255, 16, 32, 48, 255))
queued = native.control_inject("guest", "lcc_to_gicar", memoryview(frame)[1:4], 3, 250)
assert queued["state"] == "queued" and queued["direction"] == "lcc_to_gicar"
frame[2] = 0
del frame
gc.collect()
assert native.take_injection() == bytes((16, 32, 48))
assert native.control_publish("guest", 1, 4, b"CCP1" + bytes(2))["generation"] == 2
assert native.control_service("guest", 5, claim)["state"] == "accepted"
assert native.control_service("guest", 5, claim)["duplicate"]
assert native.control_receipt("guest", 5)["state"] == "accepted"
# Deny individual native heaps, then fail the interpreter allocation
# after the real Rust owner returned its detached result. Changing the
# fault mask also checks that no native scratch survives the call.
import micropython
external, internal = 1, 2
both = external | internal
native.scratch_faults(0)
try:
    native.control_poll("stale", 1)
    raise AssertionError("a stale control session could poll the current session")
except ValueError:
    pass
assert native.scratch_faults(0) == external
def poll():
    return native.control_poll("guest", 1)["records"]
for read in (native.log_files, poll):
    native.scratch_faults(both)
    try:
        read()
        raise AssertionError("read succeeded without native scratch")
    except MemoryError:
        pass
    assert native.scratch_faults(external) == both
    assert read() == []
    assert native.scratch_faults(0) == both
    micropython.heap_lock()
    try:
        read()
    except MemoryError:
        pass
    else:
        raise AssertionError("boxing succeeded with the heap locked")
    finally:
        micropython.heap_unlock()
    assert native.scratch_faults(0) == external
    assert read() == []
    assert native.scratch_faults(0) == external
assert native.control_close("guest", 6)["state"] == "closed"

# Release the parser and the GIL before boxing or raising, including
# on semantic rejection after the full command list has been decoded.
assert native.open_panel()
frame = [["fillScreen", 4258], ("when", "brew", True),
         ["drawString", "".join(("Pull", "ing")), 8, 24], ("endWhen",)]
assert native.ui_validate(frame) and native.ui_publish(frame)
frame[2][1] = "edited"
gc.collect()
assert native.panel_text() == "Pulling"
# Exercise both tuple shapes and exact opcodes through the production VM.
screen = frame[0]
# Interned and dynamically assembled strings both work. Text capacity
# counts UTF-8 bytes, including room for the terminating byte.
for op in ("drawString", "".join(("draw", "String"))):
    assert native.ui_validate([screen, (op, "☕" * 7, 1, 2)])
for op, text in ((b"drawString", "ok"), ("drawString", b"no"), ("drawString", "☕" * 8)):
    assert not native.ui_validate([screen, (op, text, 1, 2)])
assert native.ui_validate([screen, ("setTextSize", 0.25), ("setTextSize", 4),
    ("drawRightString", "g", 32, 24), ("drawLine", 1, 2, 3, 4, 5),
    ("drawSmoothLine", 1, 2, 3, 4, 5), ("drawCircle", 15, 16, 32, 0),
    ("drawArc", 16, 16, 12, 4, 0, 360, 15)])
for bad in [("drawString" + chr(0) + "x", "s", 1, 2), ("drawString", "s", 1),
            ("drawSmoothLine", 1, 2, 3, 4), ("drawCircle", 0, 0, 33, 1),
            ("drawArc", 16, 16, 12, 4, 0, 361, 15), ("drawString", "s", -1, 0),
            ("drawString", "s", 320, 0), ("setTextSize", True),
            ("setTextSize", 0.2499), ("setTextSize", 4.01), ("setTextSize", float("nan"))]:
    assert not native.ui_validate([screen, bad])
    assert native.panel_text() == "Pulling"
for bad in (frame[1:], frame[:-1], [frame[0], ("when", "brew" + chr(0) + "tail", True),
                                   frame[2], frame[3]]):
    assert not native.ui_validate(bad)
    try:
        native.ui_publish(bad)
    except ValueError:
        pass
    else:
        raise AssertionError("invalid layout accepted")
    assert native.panel_text() == "Pulling"
    assert native.ui_validate(frame)
assert native.ui_publish(frame)
frame.clear()
gc.collect()
assert native.panel_text() == "edited"
# A bloom window closing at its start must release the parser before
# the next publication. Check both the old and current workspace tuples.
screen = ("fillScreen", 4258)
traces = ("drawTaskGraph", bytes(304), bytes(76))
graph = traces + (bytes(76), 31, -32768, 600000, 70000)
for args in (graph + (70000, 70000, 1), graph + (70000, 71000, True),
             graph + (70000, 71000, 1, 90000, 2), graph[:-1] + (-1,)):
    assert not native.ui_validate([screen, args])
    try:
        native.ui_publish([screen, args])
    except ValueError:
        pass
    else:
        raise AssertionError("invalid graph admitted")
    assert native.panel_text() == "edited"
for args in (traces + (15, -32768, 600000, 70000), graph,
             graph + (70000, 71000, 1), graph + (70000, 71000, 1, 90000, 1)):
    assert native.ui_validate([screen, args]) and native.ui_publish([screen, args])
# The chart spans several native batches. A partially absent channel
# exercises the same time and sample window as panel rendering.
series = [90 + (i & 3) for i in range(60)]
landscape = native.ready_graph(series, [None, 0, 50], 93, 320, 240)
assert len(landscape) > 32
series.clear()
gc.collect()
assert landscape == native.ready_graph([90 + (i & 3) for i in range(60)],
                                        [None, 0, 50], 93, 320, 240)
assert native.ready_graph([91], [], 93, 240, 320)
# Confirm exact-width copies, including padding in a fixed native field.
assert native.identity(False, "!~") == b"!~" + bytes(63)
assert native.identity(True, "A9" * 32) == b"A9" * 32 + bytes(1)
assert native.identity(None, b"fa" * 32) == b"fa" * 32 + bytes(1)
for kind, bad in ((False, ""), (False, "x y"), (False, "x" * 65),
                  (False, b"x" + bytes(1) + b"y"), (True, "f" * 63),
                  (True, "g" * 64), (None, "F" * 64), (None, "a" * 65)):
    try:
        native.identity(kind, bad)
    except ValueError:
        pass
    else:
        raise AssertionError((kind, bad))
# A nonzero byte offset forces the buffer path to handle unaligned data.
# Drive the same field readers used by recipe edits, reviews and captures.
assert native.capture("a7" * 16) == "a7" * 16
assert native.shot_text("Espresso 42") == "Espresso 42"
assert native.shot_text("é" * 16) == "é" * 16
assert native.notes("") == ""
assert native.notes(chr(10) + "b" * 383) == chr(10) + "b" * 383
assert native.timestamp("0" * 19) == 0
assert native.timestamp("9223372036854775807") == 9223372036854775807
for reader, bad_values in (
    (native.capture, ("A" * 32, "1" * 31, "1" * 33, "g" * 32)),
    (native.shot_text, ("", b"shot", "x" + chr(127), chr(1), "é" * 17)),
    (native.notes, ("a" + chr(0) + "b", "b" * 385, b"")),
    (native.timestamp, ("", "0" * 20, "9223372036854775808", "17x", " 03", 1)),
):
    for value in bad_values:
        try:
            reader(value)
        except ValueError:
            pass
        else:
            raise AssertionError(value)
source = bytearray([255, 0, 8, 0, 255])
frame = native.make("lcc_command", memoryview(source)[1:4])
source[2] = 0
assert native.validate("lcc_command", frame)
assert native.signal("heater_request", frame) is True
assert native.encode("heater_request", False) == (2, 8, 0)
scratch = bytearray(frame)
scratch[-1] ^= 1
assert not native.validate("lcc_command", scratch)
assert native.repair("lcc_command", scratch) == frame and scratch != frame
scratch[:] = frame
decoded = native.decode("lcc_command", scratch)
scratch[:] = b""
gc.collect()
assert decoded["heater_request"] is True
try:
    native.decode("lcc_command" + chr(0) + "trailing", frame)
    raise AssertionError("truncated name admitted")
except ValueError:
    pass

class Kind:
    def __int__(self):
        # Enter the same binding during conversion of the outer argument.
        native.configure("00:11:22:33:44:55", 0)
        gc.collect()
        assert native.observed_peer() == bytes([0, 85, 68, 51, 34, 17, 0])
        return 1

native.configure(":".join(("01", "23", "45", "67", "89", "ab")), Kind())
gc.collect()
selected = bytes([1, 171, 137, 103, 69, 35, 1])
assert native.observed_peer() == selected
try:
    native.configure("00:11:22:33:44:zz", 0)
    raise AssertionError("invalid address admitted")
except ValueError:
    assert native.observed_peer() == selected
assert coffee_release.release_id() == %r
assert coffee_release.version() == "test"
total = coffee_release.size()
assert coffee_release.read(total, 0) == b""
assert len(coffee_release.read(total - 4096, 4096)) == 4096
for offset, count in ((-1, 0), (0, -1), (0, 4097), (total, 1), (total + 1, 0)):
    try:
        coffee_release.read(offset, count)
        raise AssertionError("invalid payload read")
    except ValueError:
        pass
for path, (size, digest) in %r.items():
    with coffee_release.open(path) as f:
        assert f.tell() == 0
        f.seek(0, 2)
        assert f.tell() == size
        assert f.read(1) == b""
        f.seek(0)
        data = bytearray(size)
        assert f.readinto(data) == size
        assert binascii.hexlify(hashlib.sha256(data).digest()).decode() == digest
        f.seek(-min(size, 3), 2)
        assert f.read() == data[-3:]
    try:
        f.read(1)
        raise AssertionError("closed stream remained readable")
    except OSError:
        pass
# strcmp used to open the existing prefix of the NUL-containing path.
sample = "controller/sample.bin"
for invalid in ("browser/missing", sample + chr(0) + "truncated"):
    try:
        coffee_release.open(invalid)
        raise AssertionError("missing asset opened")
    except OSError:
        pass
with coffee_release.open(sample) as f:
    f.seek(2)
    f.seek(-1, 1)
    for delta, origin in ((-2, 1), (1, 2), (-1, 0), (0, 3)):
        try:
            f.seek(delta, origin)
            raise AssertionError("invalid seek")
        except OSError:
            assert f.tell() == 1
    assert f.read(1) == bytes([0])
for path, (size, digest) in %r.items():
    source = release_assets.source_bytes(path.split("/")[-1], size)
    assert len(source) == size
    assert binascii.hexlify(hashlib.sha256(source).digest()).decode() == digest
assert len(release_assets.source_bytes("display_ui.py", 12)) == 13
print("embedded streams and frozen source decoder passed")
''' % (release_id, expected,
       {name: (len(data), hashlib.sha256(data).hexdigest())
        for name, data in files.items() if name.endswith(".py")}))
            # No controller directory or extracted asset exists at runtime.
            checked = subprocess.run([str(build / "micropython"), str(guest)],
                                     cwd=root, capture_output=True, text=True,
                                     timeout=30)
            self.assertEqual(checked.returncode, 0, checked.stdout + checked.stderr)
            self.assertIn("embedded streams and frozen source decoder passed",
                          checked.stdout)


if __name__ == "__main__":
    unittest.main()
