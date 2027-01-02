"""Compare two release builds on a ladder with every analog channel enabled."""
import json
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile


def ladder(folder, count=48):
    """Write a DC ladder with node voltages and both terminals of each element."""
    parts = [dict(id="V", kind="voltage_source", pins={"p": "n0", "n": "0"},
                  waveform={"kind": "dc", "value": "5 V"})]
    signals = ["I(V.p)", "I(V.n)"]
    for i in range(count):
        end = f"n{i + 1}" if i + 1 < count else "0"
        parts.append(dict(id=f"R{i}", kind="resistor", value="1 kOhm",
                          pins={"p": f"n{i}", "n": end}))
        signals.extend([f"V(n{i})", f"I(R{i}.p)", f"I(R{i}.n)"])
    circuit = dict(schema_version=1, ground="0", libraries=[], components=parts)
    (folder / "test.yacs_ckt").write_text(json.dumps(circuit), encoding="utf-8")
    spec = dict(schema_version=1, circuit="test.yacs_ckt",
                analysis=dict(kind="transient", initial="operating_point",
                              method="backward_euler", stop="500 us", max_step="1 us"),
                output=dict(format="csv", sampling="adaptive", analog=signals, digital=[]))
    path = folder / "test.yacs_sim"
    path.write_text(json.dumps(spec), encoding="utf-8")
    return path, len(signals)


def compare(before, after, repeats=7):
    """Alternate run order, exclude warmup and require byte-identical samples."""
    times = [[], []]
    reference = None
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        spec, count = ladder(folder)
        for i in range(repeats + 1):
            for j in (i % 2, 1 - i % 2):
                out = folder / f"run-{i}-{j}"
                subprocess.run([(before, after)[j], "run", spec, "--out", out],
                               stdout=subprocess.DEVNULL, check=True, timeout=90)
                stats = json.loads((out / "statistics.json").read_text(encoding="utf-8"))
                elapsed = stats.pop("runtime_s")
                result = (stats, (out / "analog.csv").read_bytes())
                if reference is None:
                    reference = result
                if reference != result or stats["status"] != "completed":
                    raise ValueError(f"Different or incomplete results in run {i}-{j}")
                if i:
                    times[j].append(elapsed * 1000)
    old, new = map(median, times)
    print(f"{count} probes, {repeats} runs per build, identical samples and solver statistics")
    print(f"Median simulation time: {old:.2f} ms -> {new:.2f} ms ({old / new:.2f}x)")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("Usage: python tools/benchmark_probes.py BEFORE_EXE AFTER_EXE")
    compare(*sys.argv[1:])
