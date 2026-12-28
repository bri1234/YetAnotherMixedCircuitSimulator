# YetAnotherCircuitSim

[German version](README.de.md)

YetAnotherCircuitSim simulates analog and digital circuits over time. The first example shows how voltages and logic signals change in a TTL counter with an RC reset circuit, a transistor, and an LED. The simulator is written in Rust and includes a desktop application in English and German and a command-line interface.

## Quick start on Windows and Linux

- **Windows** – Double-click [start.bat](start.bat) in the project folder.
- **Linux** – Run [start.sh](start.sh) in a desktop session. If your file manager opens the script as text, run `bash start.sh` from the project folder.

If the application is missing, Cargo builds it on first launch. This requires a Rust toolchain with Cargo and a native linker. Subsequent launches use the existing executable.

1. The application opens the TTL counter example. Keep the default settings for your first run. Close **Settings** and click **▶ Start** in the toolbar.
2. Select the signals you want to compare under **Channels** on the left. Click the plot to read the values at a specific time.
3. Scroll to zoom and drag with the right mouse button to pan. Click **Fit all** to see the full time range again.

The application follows the system language. Under **Settings → Language**, choose **English** to use English or **Automatic** to follow the system again. The change takes effect immediately and is saved for your user account. The application uses English for unsupported system languages and missing translations.

## Run another simulation

1. Click **Open job…** and choose a `simulation.json` file from one of the example folders below.
2. Review the stop time, maximum step size, and channels under **Settings**. Click **Validate job** to check the inputs before starting.
3. Click **▶ Start**. Use **Pause**, **Resume**, or **Cancel** to control the simulation.

| Task | Example |
|---|---|
| RC charging and error comparison | [rc](examples/rc/simulation.json) |
| Diode with a charge model | [diode-rc](examples/diode-rc/simulation.json) |
| CMOS inverter under load | [mixed](examples/mixed/simulation.json) |
| TTL counter with LED | [counter](examples/counter/simulation.json) |
| 74HC595 with a shared clock | [shift](examples/shift/simulation.json) |

## Save and reopen results

The application automatically creates a separate folder under `results/run-…/output` for each run. To save the result files elsewhere, select **Settings → Choose output folder…** before starting and pick an empty folder. This choice applies to the next run of the current job. Select **Automatic** to clear it.

To reopen a run, click **Open results…** and select the folder containing `metadata.json`. This file records the run status and the last accepted simulation time. Analog samples are in `analog.csv` and logic transitions are in `digital.csv`. The application keeps a copy of the job at `results/run-…/simulation.json` even when you choose a custom output folder.

**Diagnostics** shows attempted time steps and Newton iterations during and after an analog run in the same session. If a run stops unexpectedly, check `diagnostics.json` and `simulation.log` in the output folder first.

## Models and truth tables

Choose **Models → Open library…** and select a model library.

- Open [analog.json](examples/models/analog.json) and select **Characteristic curve** to view the curve and its derivative or edit the data points.
- Open [digital.toml](examples/models/digital.toml) and select **NAND2** under **Truth table**. The table shows output Y for each combination of inputs A and B. In addition to `0` and `1`, the simulator uses `X` (unknown) and `Z` (high impedance). **Export CSV…** saves all pages of the table.

The truth table supports combinational expressions and tables with up to eight single-bit inputs. The preview includes valid unsaved changes in **Source**.

## Import a KiCad schematic

1. Choose **KiCad → Open schematic…** for a `.kicad_sch` file or **KiCad → Import netlist…** for an XML export.
2. Select an empty project folder. The application creates a simulation job there and opens it.
3. Validate the job and click **▶ Start**.

Make wiring changes in KiCad. To update the project, open the corresponding job and choose **KiCad → Refresh circuit…** or **KiCad → Refresh from XML…**. Review the changes before replacing the circuit.

Importing schematics requires `kicad-cli`. If necessary, set `KICAD_CLI` to the full path of the executable. You can import XML exports directly. The importer has been tested with KiCad 10.0.3. KiCad 11 support is unverified. See the [model mapping guide](INPUT_FORMAT.md#6-kicad-10-und-11) (in German) for supported symbols.

## Command line for advanced users and developers

Run the following commands from the project root. Both launchers also accept the path to a job or a result folder. Relative paths start at the project root.

~~~powershell
.\start.bat examples\mixed\simulation.json
~~~

~~~bash
./start.sh examples/digital/results
~~~

### Validate a job, run a simulation, and open the results

Each run requires a new or empty output directory. The last command prints the NAND2 truth table in CSV format.

~~~powershell
cargo run -- check examples/mixed/simulation.json
cargo run -- run examples/mixed/simulation.json --out results/inverter
cargo run -p yacs-gui -- results/inverter
cargo run -- vectors examples/models/digital.toml NAND2
~~~

### Import and refresh a KiCad project

~~~powershell
cargo run -- import examples/kicad/hierarchy.kicad_sch --out results/board
cargo run -- run results/board/simulation.json --out results/board/run1
cargo run -- refresh examples/kicad/hierarchy.xml results/board
~~~

### Build and launch manually

After changing the source, run `cargo build --release --locked -p yacs-gui` to update the application. On Windows, you can also build the entire workspace and launch the executable directly.

~~~powershell
cargo build --release --workspace --locked
.\target\release\yacs-gui.exe examples\counter\simulation.json
~~~

## Development and verification

~~~powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --test kicad -- --include-ignored
~~~

The last command requires a local KiCad installation. To validate the schemas separately, run `python tools/check_formats.py` with Python and the `jsonschema` package installed.

The following documentation is in German.

- [Implementation, assumptions, and pending checks](UMSETZUNG.md)
- [Measurements, failure cases, and comparison with ngspice](VERGLEICH.md)
- [Design and milestones](KONZEPT.md)
- [Input](INPUT_FORMAT.md) · [Models](MODEL_FORMAT.md) · [Output](OUTPUT_FORMAT.md)

The supplied electrical characteristic curves and timing values are illustrative approximations. Validation on real-world problem circuits is still pending.
