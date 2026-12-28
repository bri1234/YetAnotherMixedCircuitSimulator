# YetAnotherCircuitSim

Rust-Simulator für analoge und digitale Transienten mit CLI und deutschsprachiger Desktop-Oberfläche. Der erste Demonstrator ist ein TTL-Zähler mit RC-Reset, Transistor und LED.

## Schnellstart unter Windows

Im Projektordner mit installiertem Rust-Toolchain ausführen.

~~~powershell
cargo build --release --workspace --locked
.\target\release\yacs-gui.exe examples\counter\simulation.json
~~~

Im Auftragsfenster lassen sich die Parameter prüfen und ändern. **Start** führt den Auftrag aus. Links die gewünschten Kanäle auswählen. **Diagnose** blendet die versuchten Zeitschritte und Newton-Iterationen ein. Die Ergebnisse stehen in `results/run-…/output`. Die Oberfläche kann auch einen Ergebnisordner als Argument öffnen.

| Aufgabe | Beispiel |
|---|---|
| RC-Ladung und Fehlervergleich | [rc](examples/rc/simulation.json) |
| Diode mit Ladungsmodell | [diode-rc](examples/diode-rc/simulation.json) |
| Elektrisch belasteter CMOS-Inverter | [mixed](examples/mixed/simulation.json) |
| TTL-Zähler mit LED | [counter](examples/counter/simulation.json) |
| 74HC595 mit gemeinsamem Takt | [shift](examples/shift/simulation.json) |
| Kennlinie im Modelleditor | [analog.json](examples/models/analog.json) |

## Kommandozeile

~~~powershell
cargo run -- check examples/mixed/simulation.json
cargo run -- run examples/mixed/simulation.json --out results/inverter
cargo run -p yacs-gui -- results/inverter
cargo run -- vectors examples/models/digital.toml NAND2
~~~

Jeder Lauf benötigt einen neuen oder leeren Zielordner. `metadata.json` enthält den Status und den letzten bestätigten Zeitpunkt. Analoge Werte stehen in `analog.csv`, Logikwechsel in `digital.csv`. Bei einem Abbruch zuerst `diagnostics.json` und `simulation.log` prüfen.

## Schaltplan aus KiCad

~~~powershell
cargo run -- import examples/kicad/hierarchy.kicad_sch --out results/platine
cargo run -- run results/platine/simulation.json --out results/platine/lauf1
cargo run -- refresh examples/kicad/hierarchy.xml results/platine
~~~

Für Schaltpläne wird `kicad-cli` benötigt. Bei Bedarf `KICAD_CLI` auf den vollständigen Programmpfad setzen. XML-Exporte lassen sich direkt importieren. KiCad 10.0.3 ist getestet, KiCad 11 noch offen. Die [Modellzuordnung](INPUT_FORMAT.md#6-kicad-10-und-11) beschreibt die unterstützten Symbole. Nutzeränderungen an der Verdrahtung gehören in KiCad.

## Entwicklung und Nachweise

~~~powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --test kicad -- --include-ignored
~~~

Der letzte Befehl benötigt eine lokale KiCad-Installation. Die separate Schemaprüfung `python tools/check_formats.py` benötigt Python mit `jsonschema`.

- [Umsetzung, Annahmen und offene Prüfungen](UMSETZUNG.md)
- [Messwerte, Fehlerfälle und Vergleich mit ngspice](VERGLEICH.md)
- [Konzept und Meilensteine](KONZEPT.md)
- [Eingabe](INPUT_FORMAT.md) · [Modelle](MODEL_FORMAT.md) · [Ausgabe](OUTPUT_FORMAT.md)

Die mitgelieferten elektrischen Kennlinien und Zeitwerte sind illustrative Näherungen. Eine Abnahme an realen Problemschaltungen steht aus.
