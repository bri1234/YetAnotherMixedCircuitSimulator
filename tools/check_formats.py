"""Check the version 1 format fixtures independently of the Rust simulator."""

import csv
import json
import tomllib
from pathlib import Path

from jsonschema import Draft202012Validator

ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = ROOT / "examples"


def require(condition, message):
    """Raise a readable validation error even when Python runs with -O."""
    if not condition:
        raise ValueError(message)


def unique_keys(pairs):
    """Reject duplicate keys before a JSON object can silently lose a value."""
    result = {}
    for key, value in pairs:
        require(key not in result, f"Duplicate JSON key: {key}")
        result[key] = value
    return result


def read_document(path):
    """Load one UTF-8 fixture, retaining unit strings and TOML structure."""
    text = path.read_text(encoding="utf-8")
    if path.suffix == ".yacs_lib_toml":
        return tomllib.loads(text)
    return json.loads(text, object_pairs_hook=unique_keys)


def load_validators():
    """Check each schema against its meta-schema and prepare local validators."""
    validators = {}
    for path in sorted((ROOT / "schemas").glob("*.schema.json")):
        schema = read_document(path)
        Draft202012Validator.check_schema(schema)
        validators[path.name.removesuffix(".schema.json")] = Draft202012Validator(schema)
    return validators


def validate_file(path, validator):
    """Check a fixture and include the filename and object path in any error."""
    data = read_document(path)
    for error in validator.iter_errors(data):
        raise ValueError(f"{path} {error.json_path}: {error.message}")
    return data


def check_references(circuit_path, circuit, output, validators):
    """Resolve the supplied examples' libraries, pins and measurement targets."""
    models = {}
    functions = {}
    families = {}
    packages = {}
    for filename in circuit.get("libraries", []):
        path = circuit_path.parent / filename
        library = validate_file(path, validators["model"])
        for name, entries in (("models", models), ("functions", functions), ("families", families), ("packages", packages)):
            for key, definition in library.get(name, {}).items():
                require(key not in entries, f"Duplicate {name} entry: {key}")
                entries[key] = definition

    pins = {}
    nets = set()
    for part in circuit["components"]:
        name = part["id"]
        require(name not in pins, f"Duplicate component: {name}")
        pins[name] = part["pins"]
        nets.update(pins[name].values())
        if "model" in part:
            model = models[part["model"]]
            if "package" in model:
                package = packages[model["package"]]
                expected = {str(n) for n in range(1, package["pins"] + 1)}
                for index, unit in enumerate(package["units"]):
                    alias = name + chr(ord("A") + index)
                    pins[alias] = dict(zip(package["pin_order"], unit, strict=True))
            else:
                expected = set(model["pins"])
            require(expected == set(pins[name]), f"Pin mismatch: {name}")
            if "family" in model:
                require(model["family"] in families, f"Unknown family: {name}")
            if "function" in model:
                require(model["function"] in functions, f"Unknown function: {name}")

    for channel in output["analog"] + output["digital"]:
        target = channel[2:-1] if channel.endswith(")") else channel
        if "." in target:
            name, pin = target.split(".")
            require(pin in pins[name], f"Unknown pin: {target}")
        else:
            require(target in nets, f"Unknown net: {target}")


def read_rows(path):
    """Read the complete, small reference CSV including its header."""
    with path.open(encoding="utf-8", newline="") as stream:
        return list(csv.reader(stream))


def check_results(directory, job, validators):
    """Cross-check metadata, channel order and independently known circuit values."""
    results = directory / "results"
    meta = validate_file(results / "metadata.json", validators["metadata"])
    stats = validate_file(results / "statistics.json", validators["statistics"])
    validate_file(results / "diagnostics.json", validators["diagnostics"])
    require((results / "simulation.log").is_file(), "Missing log")
    require(meta["status"] == stats["status"] == "completed", "Unexpected status")
    require(meta["last_time_s"] == meta["stop_s"] == stats["simulated_time_s"], "End time")
    for key, name in (("simulation", "simulation.yacs_sim"), ("circuit", "circuit.yacs_ckt")):
        require((results / meta[key]).resolve() == directory / name, key)
    for key in ("analog", "digital"):
        names = [entry["signal"] for entry in meta[key]]
        require(names == job["output"][key], f"Wrong {key} channels")

    analog = read_rows(results / "analog.csv")
    digital = read_rows(results / "digital.csv")
    require(analog[0] == ["time_s", *job["output"]["analog"]], "Analog header")
    require(digital[0] == ["time_s", "delta", "signal", "value"], "Digital header")
    if directory.name == "divider":
        expected = [[time, 5 / 2, 5 / 2000] for time in (0, 0.001, 0.002)]
        require([list(map(float, row)) for row in analog[1:]] == expected, "Divider")
        require(len(digital) == 1, "Unexpected divider events")
    if directory.name == "digital":
        expected = [
            (0, 0, "a", "0"), (0, 0, "b", "1"), (0, 0, "y", "1"),
            (5e-9, 0, "a", "1"), (6e-9, 0, "y", "0"),
            (10e-9, 0, "a", "0"), (11e-9, 0, "y", "1"),
        ]
        actual = [(float(t), int(delta), name, value) for t, delta, name, value in digital[1:]]
        require(actual == expected and len(analog) == 1, "NAND events")


def check_rejections(validators):
    """Verify that common input mistakes fail rather than falling back to defaults."""
    folder = EXAMPLES / "divider"
    job = read_document(folder / "simulation.yacs_sim")
    circuit = read_document(folder / "circuit.yacs_ckt")
    output = job["output"]
    invalid_cases = [
        ("simulation", {**job, "schema_version": 2}),
        ("simulation", {**job, "output": {**output, "analog": []}}),
        ("simulation", {**job, "output": {**output, "sampling": "adaptive"}}),
        ("simulation", {**job, "analysis": {**job["analysis"], "stop": "2 V"}}),
        ("circuit", {**circuit, "components": [{**circuit["components"][1], "value": "1 A"}]}),
        ("model", {"schema_version": 1, "models": {"bad": {"kind": "diode"}}}),
    ]
    for kind, data in invalid_cases:
        require(not validators[kind].is_valid(data), f"Invalid {kind} accepted: {data}")


def main():
    """Run schema, reference, output and rejection checks for all supplied jobs."""
    validators = load_validators()
    jobs = sorted(EXAMPLES.glob("*/simulation.yacs_sim"))
    require(len(jobs) >= 5, "Missing example jobs")
    for path in jobs:
        job = validate_file(path, validators["simulation"])
        circuit_path = path.parent / job["circuit"]
        circuit = validate_file(circuit_path, validators["circuit"])
        check_references(circuit_path, circuit, job["output"], validators)
        if path.parent.name in ("digital", "divider"):
            check_results(path.parent, job, validators)
        print(f"OK: {path.relative_to(ROOT)}")
    check_rejections(validators)
    print(f"OK: {len(validators)} schemas, {len(jobs)} jobs and negative tests")


if __name__ == "__main__":
    main()
