"""Compare the RC reference against a local ngspice shared library and YACS."""

import ctypes as ct
import csv
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SEND = ct.CFUNCTYPE(ct.c_int, ct.c_char_p, ct.c_int, ct.c_void_p)
EXIT = ct.CFUNCTYPE(ct.c_int, ct.c_int, ct.c_bool, ct.c_bool, ct.c_int, ct.c_void_p)


@SEND
def message(line, _index, _context):
    """Report ngspice warnings, version and transient statistics."""
    print(line.decode(errors="replace"))
    return 0


@EXIT
def stop(status, _unload, _quit, _index, _context):
    """Let the comparison process detect a failed ngspice run."""
    print(f"ngspice exit {status}")
    return 0


def reference(library, folder):
    """Run the same initially discharged 1 kOhm / 1 uF network in ngspice."""
    with os.add_dll_directory(str(library.parent)) if os.name == "nt" else tempfile.TemporaryDirectory():
        spice = ct.CDLL(str(library))
        spice.ngSpice_Init.argtypes = [SEND, ct.c_void_p, EXIT] + [ct.c_void_p] * 4
        spice.ngSpice_Init(message, None, stop, None, None, None, None)
        deck = [b"YACS RC", b"V1 in 0 5", b"R1 in out 1k", b"C1 out 0 1u IC=0", b".end", None]
        spice.ngSpice_Circ((ct.c_char_p * len(deck))(*deck))
        for command in ["version", "tran 10u 5m 0 50u uic", "rusage tranpoints",
                        "set numdgt=16", "wrdata reference.dat v(out)"]:
            spice.ngSpice_Command(command.encode())
        return [tuple(map(float, row.split())) for row in (folder / "reference.dat").read_text().splitlines()]


def compare(executable, library):
    """Report maximum error on each solver's own output grid, without ranking speed."""
    with tempfile.TemporaryDirectory() as name:
        folder = Path(name)
        subprocess.run([executable, "run", ROOT / "examples/rc/simulation.yacs_sim",
                        "--out", folder / "rc"], check=True)
        with (folder / "rc/analog.csv").open() as stream:
            yacs = [(float(row["time_s"]), float(row["V(out)"])) for row in csv.DictReader(stream)]
        previous = Path.cwd()
        try:
            os.chdir(folder)
            spice = reference(library, folder)
        finally:
            os.chdir(previous)
        for label, rows in (("YACS", yacs), ("ngspice", spice)):
            error = max(abs(v - 5 * (1 - math.exp(-1000 * t))) for t, v in rows)
            print(label, len(rows), "end (s)", rows[-1][0], "max error (V)", error)
            if error > 0.005 or abs(rows[-1][0] - 0.005) > 1e-10:
                raise ValueError(f"{label} failed the RC test")


if __name__ == "__main__":
    compare(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
