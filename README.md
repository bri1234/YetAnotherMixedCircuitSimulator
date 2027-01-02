# YetAnotherCircuitSim

[German version](README.de.md)

YetAnotherCircuitSim simulates analog and digital circuits over time. The first example shows how voltages and logic signals change in a TTL counter with an RC reset circuit, a transistor, and an LED. The simulator is written in Rust and includes a desktop application in English and German and a command-line interface.

## Quick start on Windows and Linux

- **Windows** – Double-click [start.bat](start.bat) in the project folder.
- **Linux** – Run [start.sh](start.sh) in a desktop session. If your file manager opens the script as text, run `bash start.sh` from the project folder.

If the application is missing, Cargo builds it on first launch. This requires a Rust toolchain with Cargo and a native linker. Subsequent launches use the existing executable.

1. Click **▶ Try example – TTL counter with LED** on the home screen. YACS checks the circuit, simulates 1 µs and displays the traces.
2. Click **Channels (9)** to see the signal names and trace colors. Click a signal to show or hide its trace immediately. Adjust **Duration** if needed, then click **▶ Run** or press **F5**.
3. Select cursor **A** or **B** and click the plot. Each trace shows both readings in its header. Click **×** next to a trace name to hide it. Click **Hide all** above the plot to hide all traces and keep the recorded data. Select it under **Channels** to show it again. Point at the time of interest and scroll up to zoom in or down to zoom out. Drag with the right mouse button to pan. Drag with the middle mouse button or **Shift + left button** to select a time range. Release to zoom all traces to that range. **Esc** cancels the selection. Double-click with the left button to show the full duration and keep both cursors in place. Click **Reset time axis** (**Fit** in a narrow pane) to show the full duration and return the cursors to 25% and 75%.

Choose **View → Home** to return home. **Help → Start guided tour** walks you through the six steps. Under **Edit → Application settings…**, choose a language and theme, move the channel panel to the right or reopen the last simulation at startup. By default, the language and theme follow the system settings.

**Apply** activates your changes and keeps the dialog open. **OK** applies changes and closes the dialog. **Cancel** or **Esc** discards any changes you haven’t applied yet. Use **View → Channels** to show or hide the sidebar in the workspace.

Press **Ctrl+O** to open a simulation, **Ctrl+Shift+S** to save it under a new name and **F5** to run it. **F1** opens help in a separate window.

## YACS file types

| Extension | Contents | Format |
|---|---|---|
| `.yacs_sim` | Simulation with a reference to the circuit | JSON |
| `.yacs_ckt` | Circuit with components and model library references | JSON |
| `.yacs_lib` | Model library | JSON |
| `.yacs_lib_toml` | Model library | TOML |

YACS requires these extensions for its inputs. When renaming older files, update the paths in `circuit` and `libraries` as well. Internal files such as `metadata.json` keep their names.

## Run your own simulation

1. Choose **Open simulation…** and select a `.yacs_sim` file, or drag it into the window. **Explore examples** opens a gallery of eight ready-to-run circuits.
2. Click **Channels** to open the sidebar and **×** to close it. Search by signal or component name and select the channels to display. **Reset selection** restores the selection saved in the simulation. The checkboxes control visibility only. By default, the desktop app records all available voltages, pin currents and logic signals. Change the selection before, during or after a run. The number in parentheses counts the visible channels.
3. Enter a positive **Duration** in the toolbar and choose the unit next to it (ps, ns, µs, ms, s, minutes or hours). Use a decimal point or comma. Minutes and hours are saved as seconds. Open **⚙ Settings** (**⚙** in narrow windows) for solver options, signal recording and output folders. **Automatic maximum step size** caps the step at 1% of the duration or the original limit, whichever is smaller, subject to the minimum and initial steps. Use **Solver settings** to adjust the method and tolerances.
4. Click **▶ Run**. YACS validates the simulation automatically. Choose **Simulation → Validate simulation** to check without running. **Save simulation as…** creates a separate `.yacs_sim` file. Use **Pause**, **Resume**, or **Cancel simulation** to control the simulation.

Channels are grouped by voltage, current and digital signal. **3/15** means that three of the 15 available channels are visible. The sidebar remembers which groups you collapse. Search temporarily reveals matches in collapsed groups. Sorting the list preserves the order and colors of the plots.

**Overlay traces** – Drag the colored name of an analog trace into another plot. A green border highlights the target. Drop the name on the green line between plots or at the top or bottom edge to create a separate plot there. Right-click the name for the same options. Traces with the same unit share a scale. For mixed plots, read voltage on the left and current on the right. Click **×** to hide an individual trace. Showing it again restores its position. The layout is saved with the simulation. The previous run follows the same grouping in separate plots. Digital signals and buses keep their own rows.

**Create a data bus** – Click **+ Bus** beside **Digital signals**. The counter example preselects `U1.Q0` through `U1.Q3` as `U1.Q[3:0]`. Click **Create** or choose 2 to 64 single-bit signals. Bit 0 (LSB) is at the top. Drag bits to rearrange them or click **Reverse order**. Under **Data buses**, choose **Bin**, **Hex** or **Dec** for each bus. Right-click a bus to edit or delete it. The step plot uses the full unsigned range (0 to 15 for a 4-bit bus). Each step shows its value when space permits. A shaded band shows the bit pattern for words containing X or Z. You can show or hide individual signals independently. A bus uses existing recordings and is saved with the simulation.

### Workspace and waveforms

Before a run, the schematic fills the workspace. Once readings are available, use the four buttons on the right of the toolbar or the **View** menu.

- **Schematic left** places the schematic beside the plots.
- **Schematic above** gives the plots the full width.
- **Plots only** and **Schematic only** each use the entire central area.

Drag the divider to resize the panes. Double-click it to restore the default split, which gives the plots about two thirds of the space. By default the schematic appears to the left of the plots. YACS remembers both split positions. In **Schematic only**, selecting a signal after a run also opens the plots. On narrow screens, hover over the icons for their labels.

The title bar shows the project name. Hover over the simulation status to see the full file path. Open **View → Properties** and search **Components and pins** by reference, model or value. Select a component to see its values and connections below the list. For components with a library model, right-click the component on the schematic or in the list and choose **Properties** or **Edit model…**. The model editor jumps to the curve or the model definition in the source. Library changes apply to all circuits that use the library. Use **Show on schematic** to locate it. Toggle the channels and properties panels in **View**. On narrow screens the panels share space and appear one at a time.

**Reading the cursors** – The plot toolbar shows both cursor times, their difference Δt and the frequency 1/|Δt|. The dots mark where A (gold) and B (blue) intersect each trace. For analog signals, Δ shows B − A in volts or amperes. Digital traces show the two logic states. A dash indicates a missing reading or an unavailable difference. Enable **Y guides** to show horizontal lines at the cursor readings.

After another run, choose **View → Compare with previous run** to show matching signals from the preceding completed run below the current traces. The traces share a time axis and have individual value scales. Each trace shows the cursor readings for its own run.

### Automatic schematic

When you open a simulation without a linked KiCad drawing, YACS generates a schematic from its netlist. This also works for all eight examples and XML imports. In the **TTL counter with LED** example, click a green wire for voltage, D1 for LED current, or a counter output in **Probe logic** mode. Click again to remove a probe.

The layout is fixed. Scroll to zoom and drag to pan. Matching net labels indicate an electrical connection even when the wires are drawn separately. A linked KiCad drawing takes precedence.

### Example simulations

| Task | Example |
|---|---|
| RC charging and error comparison | [rc](examples/rc/simulation.yacs_sim) |
| Diode with a charge model | [diode-rc](examples/diode-rc/simulation.yacs_sim) |
| CMOS inverter under load | [mixed](examples/mixed/simulation.yacs_sim) |
| TTL counter with LED | [counter](examples/counter/simulation.yacs_sim) |
| 74HC595 with a shared clock | [shift](examples/shift/simulation.yacs_sim) |
| Voltage divider | [divider](examples/divider/simulation.yacs_sim) |
| Digital NAND gate | [digital](examples/digital/simulation.yacs_sim) |
| Four gates in one IC | [quad](examples/quad/simulation.yacs_sim) |

## Save disk space when recording

Before starting a run, open **Simulation settings… → Signal recording**. Choose **Record selected signals only** and uncheck any signals you do not need. To record just a few signals, choose **Deselect all**, then search for and check at least one signal. Click **OK**.

The selection takes effect on the next run. Use **Save simulation as…** to keep it in the simulation file. You can show or hide recorded traces at any time under **Channels**. To see an omitted signal, enable it in the settings or choose **Record all signals**, then run the simulation again.

## Save and reopen results

The application automatically creates a separate folder under `results/run-…/output` for each run. If that location is read-only, YACS uses your local application data folder. The status bar shows the actual path. To save the result files elsewhere, select **Simulation settings… → Choose output folder…** before starting and pick an empty folder. This choice applies to the next run of the current simulation. Select **Use default folder** to clear it.

To reopen a run, click **Open results…** and select the folder containing `metadata.json`. This file records the run status and the last accepted simulation time. Analog samples are in `analog.csv` and logic transitions are in `digital.csv`. The application keeps a copy of the simulation file at `results/run-…/simulation.yacs_sim` even when you choose a custom output folder.

Open **Messages** or **Warnings** for advice and technical details. Click a timestamp to move the cursor to that event. After a run, click **Run statistics** next to **Simulation log** to see run time, simulated time, step sizes, step counts, Newton iterations, convergence failures and digital events. Click the tab again to close it. **View → Step diagnostics** displays step sizes, Newton iterations and rejected steps above the traces during and after an analog run in the same session.

Results update automatically for runs started in the application. If another program changes the result files, choose **File → Reload results** to read them again. If a run stops unexpectedly, check `diagnostics.json` and `simulation.log` in the output folder first.

## Models and truth tables

**Tools → Model editor** opens a separate window. Press **Ctrl+O** there to open a model library and **Ctrl+S** to save it. Open the current project’s libraries directly under **Used in this simulation**. The list remains available as a menu while you edit. Choose **Open model library… → Choose folder…** to check `.yacs_lib` and `.yacs_lib_toml` files in a folder. The list shows only valid model libraries and the names they contain. Simulation files, circuits and results are hidden. Use **Open file directly…** to select a specific file and inspect any validation errors.

- Open [analog.yacs_lib](examples/models/analog.yacs_lib) and select **Characteristic curve** to view the curve and its derivative or edit the data points.
- Open [digital.yacs_lib_toml](examples/models/digital.yacs_lib_toml) and select **NAND2** under **Truth table**. The table shows output Y for each combination of inputs A and B. In addition to `0` and `1`, the simulator uses `X` (unknown) and `Z` (high impedance). **Export table as CSV…** saves all pages of the table.

The truth table supports combinational expressions and tables with up to eight single-bit inputs. The preview includes valid unsaved changes in **Source code**.

## Simulate an LTspice schematic

1. Choose **Import circuit…** and select an LTspice schematic (`.asc`), or drag it into the window.
2. Select an empty project folder. YACS retains component positions, wires and net labels and draws the parts with its own symbols. No LTspice installation is required.
3. Click a wire for voltage or a part or terminal for current, then click **▶ Run**.

The [voltage divider](examples/ltspice/divider.asc) should produce 2.5 V at the output. In the [LED switch](examples/ltspice/led.asc), click D1 to trace the pulsed LED current.

Open **Model mapping** to review simplified YACS semiconductor models. LTspice part numbers serve as labels. YACS never loads vendor models. The imported NPN model uses 20 pF of base-emitter capacitance for more stable switching. The importer supports single sheets and selected local `.asy` symbols. See [supported symbols and limitations](INPUT_FORMAT.md#8-ltspice-import) (in German).

## Simulate a SPICE netlist

1. Choose **Import circuit…** on the home screen or drag a `.cir`, `.sp`, `.spice` or `.net` file into the window. You can also use **File → Import SPICE/LTspice…**.
2. Select an empty project folder. YACS creates a standalone simulation and draws the schematic automatically. The source file stays unchanged.
3. Adjust the probes on the schematic if needed and click **▶ Run**. Try the [RC example](examples/spice/rc.cir). The output should reach about 3.16 V after 1 ms.

The importer supports transient simulations with resistors, capacitors and independent voltage and current sources (DC, PULSE, PWL, SIN). It approximates simple diode, NPN and NMOS models with static YACS models. Unsupported features such as inductors, subcircuits and external libraries produce a line-numbered error. See the [SPICE syntax guide](INPUT_FORMAT.md#7-spice-import) (in German).

## Import a KiCad schematic

1. Choose **Import circuit…** and select a schematic (`.kicad_sch`) or an exported XML netlist.
2. Select an empty project folder. The application creates a simulation there and opens it.
3. Click a **wire** for voltage relative to ground or a **resistor** for current. For devices with multiple terminals, click the desired pin. The arrow shows the positive current direction. Click again to remove a probe. Imported net voltages are selected initially. Choose **Deselect all** to start with an empty selection.
4. Click **▶ Run**. Choose **Schematic left** or **Schematic above**. In compact mode, open the schematic menu for probes and playback controls. Move the active time cursor or choose **Play readings** to follow the readings on the schematic.

Try the [KiCad voltage divider](examples/kicad/divider.kicad_sch). Click R1 and start the simulation. The output should read 2.5 V and the current through R1 should read 2.5 mA.

- **Navigation** – Scroll to zoom, drag to pan and choose **Fit sheet** to reset the view. Use the sheet list or click a sheet box to navigate. **Find part** searches across sheets.
- **Toolbar** – **V/A** is active when a schematic opens. Click a wire to measure voltage or a pin to measure current. Use **↖** or **Esc** to switch to selection and cancel a pending difference measurement. In selection mode, click a component to open its properties. When space is limited, the **Schematic** menu contains the commands that do not fit on the toolbar.
- **Component voltage** – Hold **Shift** over a two-terminal component to see **+** and **−**. **Shift + left-click** or **middle-click** to toggle the voltage trace. `U(R1)` measures p minus n, and `U(D1)` measures anode minus cathode. This leaves individual node traces unchanged and also works after a run if the required voltages were recorded.
- **ΔV** – Click the positive wire or pin, then the negative one. Either point can be ground (0 V). Use **0/1** (Probe logic) to read the digital state of a supported gate pin.
- **Colour wires** – Colour wires by their readings at the active cursor. Toggle again to restore the KiCad palette. A dash means no sample is available at that time. If a signal is missing, enable recording for it and run the simulation again.
- **Save simulation as…** – Save your probes and voltage differences with the simulation. The file `kicad-view.json` next to `circuit.yacs_ckt` links to the original drawing. For older projects and XML imports, use **Tools → KiCad → Link schematic…** to attach the matching schematic.

Make wiring changes in KiCad. To update the project, open the corresponding simulation and choose **Tools → KiCad → Refresh circuit…** for either a schematic or an XML netlist. Review the changes before replacing the circuit.

Importing schematics requires `kicad-cli`. If necessary, set `KICAD_CLI` to the full path of the executable. You can import XML exports directly. The importer has been tested with KiCad 10.0.3. KiCad 11 support is unverified. See the [model mapping guide](INPUT_FORMAT.md#6-kicad-10-und-11) (in German) for supported symbols.

**Optional KiCad 11 connection** – **Import from KiCad 11 (IPC)…** asks the running editor for the saved root sheet. Save all edits first. Enable the IPC API and use a Python interpreter with the [KiCad schematic bindings](https://docs.kicad.org/kicad-python/schematic.html). Set `KICAD_PYTHON` to the interpreter’s full path if needed. Netlist generation still uses `kicad-cli`. File import works without Python.

## Command line for advanced users and developers

Run the following commands from the project root. Both launchers also accept the path to a simulation file or a result folder. Relative paths start at the project root.

~~~powershell
.\start.bat examples\mixed\simulation.yacs_sim
~~~

~~~bash
./start.sh examples/digital/results
~~~

### Validate and run a simulation, then open the results

Each run requires a new or empty output directory. The last command prints the NAND2 truth table in CSV format.

~~~powershell
cargo run -- check examples/mixed/simulation.yacs_sim
cargo run -- run examples/mixed/simulation.yacs_sim --out results/inverter
cargo run -p yacs-gui -- results/inverter
cargo run -- vectors examples/models/digital.yacs_lib_toml NAND2
~~~

### Import and simulate an LTspice schematic

~~~powershell
cargo run -- import examples/ltspice/divider.asc --out results/lt-divider
cargo run -- run results/lt-divider/simulation.yacs_sim --out results/lt-divider/run1
~~~

### Import and simulate a SPICE netlist

~~~powershell
cargo run -- import examples/spice/rc.cir --out results/spice-rc
cargo run -- run results/spice-rc/simulation.yacs_sim --out results/spice-rc/run1
~~~

### Import and refresh a KiCad project

~~~powershell
cargo run -- import examples/kicad/hierarchy.kicad_sch --out results/board
cargo run -- run results/board/simulation.yacs_sim --out results/board/run1
cargo run -- refresh examples/kicad/hierarchy.xml results/board
~~~

### Build and launch manually

After changing the source, run `cargo build --release --locked -p yacs-gui` to update the application. On Windows, you can also build the entire workspace and launch the executable directly.

~~~powershell
cargo build --release --workspace --locked
.\target\release\yacs-gui.exe examples\counter\simulation.yacs_sim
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
