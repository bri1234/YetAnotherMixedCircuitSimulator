# YetAnotherCircuitSim

[German version](README.de.md)

YetAnotherCircuitSim simulates analog and digital circuits over time. The first example shows how voltages and logic signals change in a TTL counter with an RC reset circuit, a transistor, and an LED. The simulator is written in Rust and includes a desktop application in English and German and a command-line interface.

## Quick start on Windows and Linux

- **Windows** – Double-click [start.bat](start.bat) in the project folder.
- **Linux** – Run [start.sh](start.sh) in a desktop session. If your file manager opens the script as text, run `bash start.sh` from the project folder.

If the application is missing, Cargo builds it on first launch. This requires a Rust toolchain with Cargo and a native linker. Subsequent launches use the existing executable.

1. Choose **Start guided tour → Open TTL counter**. You can exit the six-step tour at any time and restart it under **Help**.
2. Click **Validate job**. Keep the recommended signals and stop time for now. Click **Next** twice in the tour, then **▶ Start**.
3. Select cursor **A** or **B** and click the plot. The channel list shows both readings. Scroll to zoom or drag with the right mouse button to pan. Click **Fit all** to reset the time range.

Click **YACS** in the top left to return home. In **Settings**, choose a language and a light or dark theme, swap the side panels or reopen the last job at startup. By default, the language and theme follow the system settings.

## Run your own simulation

1. Choose **Open job…** and select a `simulation.json` file, or drag it into the window. **Explore examples** opens a gallery of eight ready-to-run circuits.
2. In **Channels**, search by signal or component name and select the channels to record. **Use recommended** restores the selection saved in the job. After a run, the sidebar separates **Display** and **Next run**.
3. Under **Settings**, choose a stop time and unit. **Automatic step limit** caps the step at 1% of the duration or the original limit, whichever is smaller, subject to the minimum and initial steps. Use **Advanced** to adjust the method and tolerances.
4. Choose **Save as…** to save the job as a separate JSON file. Click **▶ Start** to run it. Use **Pause**, **Resume**, or **Cancel** to control the simulation.

### Automatic schematic

When you open a job without a linked KiCad drawing, YACS generates a schematic from its netlist. This also works for all eight examples and XML imports. In the **TTL counter with LED** example, click a green wire for voltage, D1 for LED current, or a counter output in **Logic** mode. Click again to remove a probe.

The layout is fixed. Scroll to zoom and drag to pan. Matching net labels indicate an electrical connection even when the wires are drawn separately. A linked KiCad drawing takes precedence.

### Example jobs

| Task | Example |
|---|---|
| RC charging and error comparison | [rc](examples/rc/simulation.json) |
| Diode with a charge model | [diode-rc](examples/diode-rc/simulation.json) |
| CMOS inverter under load | [mixed](examples/mixed/simulation.json) |
| TTL counter with LED | [counter](examples/counter/simulation.json) |
| 74HC595 with a shared clock | [shift](examples/shift/simulation.json) |
| Voltage divider | [divider](examples/divider/simulation.json) |
| Digital NAND gate | [digital](examples/digital/simulation.json) |
| Four gates in one IC | [quad](examples/quad/simulation.json) |

## Save and reopen results

The application automatically creates a separate folder under `results/run-…/output` for each run. If that location is read-only, YACS uses your local application data folder. The status bar shows the actual path. To save the result files elsewhere, select **Settings → Choose output folder…** before starting and pick an empty folder. This choice applies to the next run of the current job. Select **Automatic** to clear it.

To reopen a run, click **Open results…** and select the folder containing `metadata.json`. This file records the run status and the last accepted simulation time. Analog samples are in `analog.csv` and logic transitions are in `digital.csv`. The application keeps a copy of the job at `results/run-…/simulation.json` even when you choose a custom output folder.

Open **Messages** or **Warnings** for advice and technical details. Click a timestamp to move the cursor to that event. **Log** opens the simulation log. **Diagnostics** shows attempted time steps and Newton iterations during and after an analog run in the same session. If a run stops unexpectedly, check `diagnostics.json` and `simulation.log` in the output folder first.

## Models and truth tables

Choose **Models → Open library…** and select a model library.

- Open [analog.json](examples/models/analog.json) and select **Characteristic curve** to view the curve and its derivative or edit the data points.
- Open [digital.toml](examples/models/digital.toml) and select **NAND2** under **Truth table**. The table shows output Y for each combination of inputs A and B. In addition to `0` and `1`, the simulator uses `X` (unknown) and `Z` (high impedance). **Export CSV…** saves all pages of the table.

The truth table supports combinational expressions and tables with up to eight single-bit inputs. The preview includes valid unsaved changes in **Source**.

## Simulate an LTspice schematic

1. Choose **Import circuit…** and select an LTspice schematic (`.asc`), or drag it into the window.
2. Select an empty project folder. YACS retains component positions, wires and net labels and draws the parts with its own symbols. No LTspice installation is required.
3. Click a wire for voltage or a part or terminal for current, then click **▶ Start**.

The [voltage divider](examples/ltspice/divider.asc) should produce 2.5 V at the output. In the [LED switch](examples/ltspice/led.asc), click D1 to trace the pulsed LED current.

Open **Model mapping** to review simplified YACS semiconductor models. LTspice part numbers serve as labels. YACS never loads vendor models. The imported NPN model uses 20 pF of base-emitter capacitance for more stable switching. The importer supports single sheets and selected local `.asy` symbols. See [supported symbols and limitations](INPUT_FORMAT.md#8-ltspice-import) (in German).

## Simulate a SPICE netlist

1. Choose **Import circuit…** on the home screen or drag a `.cir`, `.sp`, `.spice` or `.net` file into the window. You can also use **SPICE / LTspice…** in the workspace.
2. Select an empty project folder. YACS creates a standalone job and draws the schematic automatically. The source file stays unchanged.
3. Adjust the probes on the schematic if needed and click **▶ Start**. Try the [RC example](examples/spice/rc.cir). The output should reach about 3.16 V after 1 ms.

The importer supports transient simulations with resistors, capacitors and independent voltage and current sources (DC, PULSE, PWL, SIN). It approximates simple diode, NPN and NMOS models with static YACS models. Unsupported features such as inductors, subcircuits and external libraries produce a line-numbered error. See the [SPICE syntax guide](INPUT_FORMAT.md#7-spice-import) (in German).

## Import a KiCad schematic

1. Choose **Import circuit…** and select a schematic (`.kicad_sch`) or an exported XML netlist.
2. Select an empty project folder. The application creates a simulation job there and opens it.
3. Click a **wire** for voltage relative to ground or a **resistor** for current. For devices with multiple terminals, click the desired pin. The arrow shows the positive current direction. Click again to remove a probe. Imported net voltages are selected initially. Choose **Clear** to start with an empty selection.
4. Validate the job and click **▶ Start**. **Split** shows the schematic and traces together. Drag the divider to adjust the height. Move the active time cursor or choose **Play** to follow the readings on the schematic.

Try the [KiCad voltage divider](examples/kicad/divider.kicad_sch). Click R1 and start the simulation. The output should read 2.5 V and the current through R1 should read 2.5 mA.

- **Navigation** – Scroll to zoom, drag to pan and choose **Fit all** to reset the view. Use the sheet list or click a sheet box to navigate. **Find part** searches across sheets.
- **ΔV** – Click the positive measurement point followed by the negative one. Use **Logic** to read the digital state of a supported gate pin.
- **Value colours** – Colour wires by their readings at the active cursor. Toggle again to restore the KiCad palette. A dash means no sample is available at that time. Run the simulation again to record newly added channels.
- **Save as…** – Save your probes and voltage differences with the job. The file `kicad-view.json` next to `circuit.json` links to the original drawing. For older projects and XML imports, use **KiCad → Link schematic…** to attach the matching schematic.

Make wiring changes in KiCad. To update the project, open the corresponding job and choose **KiCad → Refresh circuit…** for either a schematic or an XML netlist. Review the changes before replacing the circuit.

Importing schematics requires `kicad-cli`. If necessary, set `KICAD_CLI` to the full path of the executable. You can import XML exports directly. The importer has been tested with KiCad 10.0.3. KiCad 11 support is unverified. See the [model mapping guide](INPUT_FORMAT.md#6-kicad-10-und-11) (in German) for supported symbols.

**Optional KiCad 11 connection** – **Open from KiCad 11 (IPC)…** asks the running editor for the saved root sheet. Save all edits first. Enable the IPC API and use a Python interpreter with the [KiCad schematic bindings](https://docs.kicad.org/kicad-python/schematic.html). Set `KICAD_PYTHON` to the interpreter’s full path if needed. Netlist generation still uses `kicad-cli`. File import works without Python.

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

### Import and simulate an LTspice schematic

~~~powershell
cargo run -- import examples/ltspice/divider.asc --out results/lt-divider
cargo run -- run results/lt-divider/simulation.json --out results/lt-divider/run1
~~~

### Import and simulate a SPICE netlist

~~~powershell
cargo run -- import examples/spice/rc.cir --out results/spice-rc
cargo run -- run results/spice-rc/simulation.json --out results/spice-rc/run1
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
