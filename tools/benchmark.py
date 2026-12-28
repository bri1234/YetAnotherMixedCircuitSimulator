"""Run reproducible examples and synthetic scaling checks on a local YACS build."""
import csv
import ctypes
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / "target/release/yacs.exe"


def peak_memory(process):
    """Read the Windows process peak working set after exit, if supported."""
    if os.name != "nt":
        return "–"
    counters = (ctypes.c_size_t * 16)()
    size = ctypes.sizeof(ctypes.c_size_t) * 8 + 8
    success = ctypes.windll.psapi.GetProcessMemoryInfo(
        ctypes.c_void_p(int(process._handle)), ctypes.byref(counters), size
    )
    if not success:
        return "–"
    return f"{ctypes.c_size_t.from_buffer(counters, 8).value / 1048576:.1f}"


def read(path):
    """Read JSON without depending on the local Windows code page."""
    return json.loads(path.read_text(encoding="utf-8"))


def execute(folder, name, job):
    """Invoke an isolated CLI run, fail on timeouts and verify the end time."""
    path = folder / "simulation.yacs_sim"
    path.write_text(json.dumps(job), encoding="utf-8")
    out = folder / name
    with subprocess.Popen([BIN, "run", path, "--out", out], stdout=subprocess.DEVNULL,
                          stderr=subprocess.PIPE, text=True) as process:
        try:
            _, errors = process.communicate(timeout=90)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            raise
        memory = peak_memory(process)
    if process.returncode:
        print(f"| {name} | Fehler | {errors.strip()} |")
        return None
    stats = read(out / "statistics.json")
    meta = read(out / "metadata.json")
    if meta["status"] != "completed" or meta["last_time_s"] != meta["stop_s"]:
        raise ValueError(f"{name} stopped prematurely")
    minimum = stats["minimum_step_s"]
    step = f"{minimum:.4g}" if minimum else "–"
    with (out / "digital.csv").open() as stream:
        events = [row for row in csv.DictReader(stream) if float(row["time_s"]) > 0]
    with (out / "analog.csv").open() as stream:
        analog = list(csv.DictReader(stream))
    print(f"| {name} | {meta['last_time_s']:.5g} | {stats['runtime_s']*1000:.2f} | {memory} | "
          f"{stats['accepted_steps']} | {stats['rejected_steps']} | {stats['newton_iterations']} | "
          f"{step} | {len(events)} |")
    return analog, events


def scaled(folder, count, digital):
    """Generate an equal-resistor ladder or a chain of delayed NAND inverters."""
    if digital:
        parts = [dict(id="D", kind="logic_source", pins={"y":"n0"}, events=[["0 ns","0"],["5 ns","1"]])]
        for k in range(count):
            parts.append(dict(id=f"U{k}",model="NAND_ideal",pins={"A":f"n{k}","B":f"n{k}","Y":f"n{k+1}"}))
        libraries = [str(ROOT / "examples/models/digital.yacs_lib_toml")]
    else:
        parts = [dict(id="V",kind="voltage_source",pins={"p":"n0","n":"0"},waveform={"kind":"dc","value":"5 V"})]
        for k in range(count):
            parts.append(dict(id=f"R{k}",kind="resistor",pins={"p":f"n{k}","n":f"n{k+1}" if k+1<count else "0"},value="1 kOhm"))
        libraries = []
    circuit = dict(schema_version=1,ground="0",components=parts,libraries=libraries)
    (folder / "test.yacs_ckt").write_text(json.dumps(circuit),encoding="utf-8")
    job = read(ROOT / "examples/digital/simulation.yacs_sim")
    job["circuit"]="test.yacs_ckt"
    job["analysis"].update(stop="300 ns",max_step="30 ns")
    job["output"].update(analog=[] if digital else [f"V(n{count//2})"],digital=[f"n{count}"] if digital else [])
    name = ("NAND" if digital else "R") + str(count)
    data = execute(folder,name,job)
    if not data:
        return False
    analog, events = data
    if digital:
        return len(events)==1 and abs(float(events[0]["time_s"])-(count+5)*1e-9)<1e-15
    return all(abs(float(row[f"V(n{count//2})"])-2.5)<1e-8 for row in analog)


def report(folder):
    """Report CPU-independent signal checks separately from observed run times."""
    print("| Fall | Ende s | Lauf ms | RAM MiB | Schritte | verworfen | Newton | min. h s | Wechsel |")
    print("|---|---|---|---|---|---|---|---|---|")
    details = []
    ok = True
    for path in sorted((ROOT / "examples").glob("*/simulation.yacs_sim")):
        name = path.parent.name
        job = read(path)
        job["circuit"]=str(path.parent/job["circuit"])
        job["analysis"].pop("solver",None)
        base = execute(folder,name,job)
        if not base:
            ok=False
            continue
        if name in ("rc","mixed","counter","diode-rc"):
            n,unit=job["analysis"]["max_step"].split()
            job["analysis"].update(max_step=f"{float(n)/2} {unit}",solver={"rtol":1e-5,"atol_v":"0.1 uV","atol_i":"0.1 nA"})
            fine=execute(folder,name+"-fein",job)
            if not fine:
                ok=False
                continue
            if name=="rc":
                for label,result in [("Standard",base),("Fein",fine)]:
                    err=max(abs(float(r["V(out)"])-5*(1-math.exp(-1000*float(r["time_s"])))) for r in result[0])
                    ok &= err < 0.005
                    details.append(f"RC {label}, maximale Abweichung von der Exponentialfunktion {err*1000:.4g} mV.")
            if name=="diode-rc":
                details.append(f"Diodenspannung am Ende {float(base[0][-1]['V(out)'])*1000:.6f} mV, verfeinert {float(fine[0][-1]['V(out)'])*1000:.6f} mV.")
            if base[1]:
                same=[(e["signal"],e["value"]) for e in base[1]]==[(e["signal"],e["value"]) for e in fine[1]]
                ok &= same
                delta=max(abs(float(x["time_s"])-float(y["time_s"])) for x,y in zip(base[1],fine[1]))
                times=", ".join(f"{float(e['time_s'])*1e9:.6g}" for e in base[1])
                details.append(f"{name}, Flanken in ns bei {times}. Maximale Verschiebung {delta*1e9:.5g} ns.")
    for digital in (False,True):
        for size in (16,64,256):
            ok &= scaled(folder,size,digital)
    print()
    for line in details:
        print("-",line)
    if not ok:
        raise ValueError("one or more checks failed")


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as temp:
        report(Path(temp))
