# YetAnotherCircuitSim

[Englische Version](README.md)

YetAnotherCircuitSim simuliert analoge und digitale Schaltungen im Zeitverlauf. Am Beispiel eines TTL-Zählers mit RC-Reset, Transistor und LED kannst du den Verlauf der Spannungen und die Schaltvorgänge verfolgen. Der Simulator ist in Rust geschrieben und bietet eine Desktop-Oberfläche auf Deutsch und Englisch sowie eine Kommandozeile.

## Schnellstart unter Windows und Linux

- **Windows** – Doppelklicke im Projektordner auf [start.bat](start.bat).
- **Linux** – Starte [start.sh](start.sh) in einer grafischen Sitzung. Wenn dein Dateimanager das Skript als Text öffnet, führe im Projektordner `bash start.sh` aus.

Beim ersten Start erstellt Cargo das Programm, falls es noch fehlt. Dafür brauchst du eine Rust-Toolchain mit Cargo und einen nativen Linker. Danach verwenden die Startskripte die vorhandene Programmdatei.

1. Das Programm öffnet den TTL-Zähler. Für den ersten Lauf kannst du die voreingestellten Werte übernehmen. Schließe das Fenster **Einstellungen** und klicke oben auf **▶ Start**.
2. Wähle links unter **Messkanäle** die Signale aus, die du vergleichen möchtest. Klicke ins Diagramm, um die Werte zu einem bestimmten Zeitpunkt abzulesen.
3. Mit dem Mausrad zoomst du in den Verlauf. Ziehe mit der rechten Maustaste, um den Ausschnitt zu verschieben. **Gesamt** zeigt wieder den ganzen Verlauf.

Die Oberfläche folgt der Systemsprache. Unter **Einstellungen → Sprache** kannst du **Deutsch**, **English** oder **Automatisch** wählen. In der englischen Oberfläche führt **Settings → Language → Deutsch** zurück. Die Auswahl gilt sofort und bleibt für dein Benutzerkonto gespeichert. Bei nicht unterstützten Systemsprachen und fehlenden Übersetzungen verwendet die Oberfläche Englisch.

## Einen anderen Auftrag simulieren

1. Klicke auf **Auftrag…** und öffne die Datei `simulation.json` aus einem der folgenden Beispielordner.
2. Prüfe unter **Einstellungen** die Endzeit, die maximale Schrittweite und die Messkanäle. Mit **Auftrag prüfen** kannst du die Eingaben vor dem Start kontrollieren.
3. Klicke auf **▶ Start**. Während der Simulation kannst du den Lauf mit **Pause** anhalten, mit **Fortsetzen** weiterlaufen lassen oder mit **Abbrechen** beenden.

| Aufgabe | Beispiel |
|---|---|
| RC-Ladung und Fehlervergleich | [rc](examples/rc/simulation.json) |
| Diode mit Ladungsmodell | [diode-rc](examples/diode-rc/simulation.json) |
| Elektrisch belasteter CMOS-Inverter | [mixed](examples/mixed/simulation.json) |
| TTL-Zähler mit LED | [counter](examples/counter/simulation.json) |
| 74HC595 mit gemeinsamem Takt | [shift](examples/shift/simulation.json) |

## Ergebnisse speichern und öffnen

Für jeden Lauf legt das Programm automatisch einen eigenen Ordner unter `results/run-…/output` an. Wenn du die Ergebnisdateien an einem anderen Ort speichern möchtest, wähle vor dem Start **Einstellungen → Ausgabeordner wählen…** und gib einen leeren Ordner an. Die Auswahl gilt für den nächsten Lauf dieses Auftrags. **Automatisch** hebt sie wieder auf.

Über **Ergebnis öffnen…** kannst du später den Ordner mit der Datei `metadata.json` auswählen. Die Datei enthält den Status und den letzten bestätigten Simulationszeitpunkt. Analoge Messwerte stehen in `analog.csv`, digitale Signalwechsel in `digital.csv`. Eine Kopie des Auftrags bleibt auch bei eigener Ordnerwahl unter `results/run-…/simulation.json` erhalten.

**Diagnose** zeigt während und nach einem analogen Lauf in derselben Sitzung die versuchten Zeitschritte und Newton-Iterationen. Bei einem unerwarteten Abbruch prüfe zuerst `diagnostics.json` und `simulation.log` im Ergebnisordner.

## Modelle und Wahrheitstabellen

Öffne **Modelle → Bibliothek öffnen…** und wähle eine Modellbibliothek.

- Mit [analog.json](examples/models/analog.json) kannst du unter **Kennlinie** die Kurve und ihre Ableitung betrachten und die Stützpunkte bearbeiten.
- Öffne [digital.toml](examples/models/digital.toml) und wähle unter **Wahrheitstabelle** die Funktion **NAND2**. Die Tabelle zeigt für jede Kombination der Eingänge A und B den Ausgang Y. Neben `0` und `1` gibt es `X` (unbekannt) und `Z` (hochohmig). **CSV exportieren…** speichert alle Seiten der Tabelle.

Die Wahrheitstabelle unterstützt kombinatorische Ausdrücke und Tabellen mit bis zu acht Eingängen von jeweils einem Bit. Die Vorschau berücksichtigt auch gültige, noch nicht gespeicherte Änderungen im **Quelltext**.

## Schaltplan aus KiCad übernehmen

1. Wähle **KiCad → Schaltplan öffnen…** für eine `.kicad_sch`-Datei oder **KiCad → Netzliste importieren…** für einen XML-Export.
2. Wähle einen leeren Projektordner. Das Programm legt dort den Simulationsauftrag an und öffnet ihn.
3. Prüfe den Auftrag und klicke auf **▶ Start**.

Ändere die Verdrahtung in KiCad. Öffne zum Aktualisieren den zugehörigen Auftrag und wähle **KiCad → Schaltung aktualisieren…** oder **KiCad → Aus XML aktualisieren…**. Prüfe die angezeigten Änderungen, bevor du die Schaltung ersetzt.

Für Schaltpläne wird `kicad-cli` benötigt. Setze bei Bedarf `KICAD_CLI` auf den vollständigen Programmpfad. XML-Exporte lassen sich direkt importieren. KiCad 10.0.3 ist getestet, KiCad 11 noch offen. Die [Modellzuordnung](INPUT_FORMAT.md#6-kicad-10-und-11) beschreibt die unterstützten Symbole.

## Kommandozeile für Fortgeschrittene und Entwickler

Führe die folgenden Befehle im Projektordner aus. Die Startskripte akzeptieren auch den Pfad zu einem Auftrag oder Ergebnisordner. Relative Pfade beziehen sich auf den Projektordner.

~~~powershell
.\start.bat examples\mixed\simulation.json
~~~

~~~bash
./start.sh examples/digital/results
~~~

### Auftrag prüfen, simulieren und Ergebnisse öffnen

Jeder Lauf benötigt einen neuen oder leeren Zielordner. Der letzte Befehl gibt die Wahrheitstabelle für NAND2 als CSV aus.

~~~powershell
cargo run -- check examples/mixed/simulation.json
cargo run -- run examples/mixed/simulation.json --out results/inverter
cargo run -p yacs-gui -- results/inverter
cargo run -- vectors examples/models/digital.toml NAND2
~~~

### KiCad-Projekt importieren und aktualisieren

~~~powershell
cargo run -- import examples/kicad/hierarchy.kicad_sch --out results/platine
cargo run -- run results/platine/simulation.json --out results/platine/lauf1
cargo run -- refresh examples/kicad/hierarchy.xml results/platine
~~~

### Programm erstellen und manuell starten

Nach Änderungen am Quellcode aktualisiert `cargo build --release --locked -p yacs-gui` die Oberfläche. Unter Windows kannst du auch den gesamten Arbeitsbereich erstellen und die Programmdatei direkt starten.

~~~powershell
cargo build --release --workspace --locked
.\target\release\yacs-gui.exe examples\counter\simulation.json
~~~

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
