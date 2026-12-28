"""Compare a loaded 5 V inverter using YACS, MOS level 1 and XSPICE."""
import ctypes as ct
import csv
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from compare_rc import ROOT, EXIT, SEND, message, stop

SOURCE = [
    "5 V inverter",
    "V1 vcc 0 5",
    "V2 clk 0 pulse(0 5 10n 2n 2n 30n 80n)",
    "Cload out 0 20p",
    "Cin clk 0 4p",
]
MOS = [
    "Mp out clk vcc vcc pch W=10u L=1u",
    "Mn out clk 0 0 nch W=10u L=1u",
    ".model pch PMOS (level=1 vto=-1 kp=110u)",
    ".model nch NMOS (level=1 vto=1 kp=140u)",
]
DIGITAL = [
    "Ain [clk] [din] receiver",
    "Ainv din dout inv",
    "Aout [dout] [drive] driver",
    "Rout drive out 160",
    ".model receiver adc_bridge(in_low=2.5 in_high=2.5 rise_delay=1p fall_delay=1p)",
    ".model inv d_inverter(rise_delay=6n fall_delay=5n input_load=1f)",
    ".model driver dac_bridge(out_low=0 out_high=5 out_undef=2.5 t_rise=5n t_fall=4n)",
]


def simulate(library, model, name):
    """Run a fresh transient and load time and output voltage from wrdata."""
    deck = [line.encode() for line in SOURCE + model + [".end"]] + [None]
    library.ngSpice_Circ((ct.c_char_p * len(deck))(*deck))
    for command in ["tran 10p 160n 0 100p", "set numdgt=16", f"wrdata {name}.dat v(out)"]:
        library.ngSpice_Command(command.encode())
    return [tuple(map(float, s.split())) for s in Path(f"{name}.dat").read_text().splitlines()]


def crossings(name, samples):
    """Measure all rising and falling 2.5 V crossings after settling."""
    times = []
    for (a, x), (b, y) in zip(samples, samples[1:]):
        if b > 10e-9 and (x < 2.5) != (y < 2.5):
            times.append((a + (b-a)*(2.5-x)/(y-x))*1e9)
    print(name, "end", samples[-1][0], "points", len(samples),
          "output crossings (ns)", [round(t, 5) for t in times])
    if len(times) != 4 or abs(samples[-1][0]-160e-9) > 1e-14:
        raise ValueError(f"{name}: wrong transition count or end time")


def compare(executable, path, modules):
    """Load the local ngspice installation and request both comparison models."""
    subprocess.run([executable, "run", ROOT/"examples/mixed/simulation.yacs_sim","--out","results"], check=True)
    with Path("results/analog.csv").open() as stream:
        crossings("YACS", [(float(r["time_s"]),float(r["V(out_n)"])) for r in csv.DictReader(stream)])
    with os.add_dll_directory(str(path.parent)):
        library = ct.CDLL(str(path))
        library.ngSpice_Init.argtypes = [SEND, ct.c_void_p, EXIT] + [ct.c_void_p] * 4
        library.ngSpice_Init(message, None, stop, None, None, None, None)
        for module in ("analog.cm", "digital.cm"):
            short = ct.create_unicode_buffer(32768)
            if not ct.windll.kernel32.GetShortPathNameW(str(modules/module), short, len(short)):
                raise OSError(module)
            library.ngSpice_Command(f"codemodel {short.value.replace(chr(92), '/')}".encode())
        crossings("MOS", simulate(library, MOS, "mos"))
        library.ngSpice_Command(b"destroy all")
        crossings("XSPICE", simulate(library, DIGITAL, "digital"))


if __name__ == "__main__":
    exe, dll, models = [Path(arg).resolve() for arg in sys.argv[1:]]
    previous = Path.cwd()
    with tempfile.TemporaryDirectory() as work:
        try:
            os.chdir(work)
            compare(exe, dll, models)
        finally:
            os.chdir(previous)
