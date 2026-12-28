# YetAnotherCircuitSim

[Englische Version](README.md)

YetAnotherCircuitSim simuliert analoge und digitale Schaltungen im Zeitverlauf. Am Beispiel eines TTL-Zählers mit RC-Reset, Transistor und LED kannst du den Verlauf der Spannungen und die Schaltvorgänge verfolgen. Der Simulator ist in Rust geschrieben und bietet eine Desktop-Oberfläche auf Deutsch und Englisch sowie eine Kommandozeile.

## Schnellstart unter Windows und Linux

- **Windows** – Doppelklicke im Projektordner auf [start.bat](start.bat).
- **Linux** – Starte [start.sh](start.sh) in einer grafischen Sitzung. Wenn dein Dateimanager das Skript als Text öffnet, führe im Projektordner `bash start.sh` aus.

Beim ersten Start erstellt Cargo das Programm, falls es noch fehlt. Dafür brauchst du eine Rust-Toolchain mit Cargo und einen nativen Linker. Danach verwenden die Startskripte die vorhandene Programmdatei.

1. Wähle **Einführung starten → TTL-Zähler öffnen**. Die Einführung begleitet dich in sechs Schritten und lässt sich jederzeit beenden. Unter **Hilfe** kannst du sie erneut starten.
2. Klicke auf **Simulation prüfen**. Behalte zunächst die empfohlenen Messkanäle und die Endzeit bei. Klicke in der Einführung zweimal auf **Weiter** und dann auf **▶ Simulation starten**.
3. Wähle Cursor **A** oder **B** und klicke ins Diagramm. Die Messkanäle zeigen die Werte beider Zeitpunkte. Zoome mit dem Mausrad oder verschiebe den Ausschnitt mit gedrückter rechter Maustaste. **Zeitachse zurücksetzen** zeigt den ganzen Verlauf und setzt die Cursor auf 25 % und 75 % der Simulationsdauer.

Mit **YACS** oben links kommst du zur Startseite. Unter **Einstellungen** kannst du die Sprache und das helle oder dunkle Design wählen, die Seitenleisten tauschen und die letzte Simulation beim Programmstart öffnen lassen. Die Vorgabe folgt den Systemeinstellungen. In der englischen Oberfläche führt **Settings → Language → Deutsch** zurück.

## Eigene Simulation starten

1. Klicke auf **Simulation öffnen…** und wähle eine Datei mit der Endung `.yacs_sim` aus. Alternativ kannst du die Datei in das Fenster ziehen. Unter **Beispiele erkunden** findest du acht vorbereitete Schaltungen.
2. Suche unter **Messkanäle** nach dem Namen eines Signals oder Bauteils und wähle die gewünschten Kanäle aus. **Auswahl zurücksetzen** stellt die in der Simulationsdatei gespeicherte Auswahl wieder her. Nach einem Lauf trennt die Seitenleiste **Messwerte** und **Nächster Lauf**.
3. Wähle unter **Einstellungen** die Endzeit und die Einheit. **Max. Schrittweite automatisch** begrenzt die Schrittweite auf ein Hundertstel der Dauer oder den kleineren Vorgabewert, soweit die Mindest- und Anfangsschritte dies erlauben. Unter **Solver-Einstellungen** kannst du das Verfahren und die Toleranzen einstellen.
4. Mit **Simulation speichern unter…** legst du eine eigene `.yacs_sim`-Datei an. Klicke anschließend auf **▶ Simulation starten**. Mit **Pausieren**, **Fortsetzen** und **Simulation abbrechen** steuerst du den Lauf.

### YACS-Dateitypen

| Endung | Inhalt | Format |
|---|---|---|
| `.yacs_sim` | Simulation mit Verweis auf die Schaltung | JSON |
| `.yacs_ckt` | Schaltung mit Bauteilen und Verweisen auf Modellbibliotheken | JSON |
| `.yacs_lib` | Modellbibliothek | JSON |
| `.yacs_lib_toml` | Modellbibliothek | TOML |

YACS akzeptiert für diese Eingaben nur die aufgeführten Endungen. Passe bei eigenen älteren Dateien auch die Verweise in `circuit` und `libraries` an. Interne Dateien wie `metadata.json` behalten ihren Namen.

### Automatischer Schaltplan

Beim Öffnen einer Simulation ohne verknüpfte KiCad-Zeichnung erzeugt YACS den Schaltplan direkt aus der Netzliste. Das funktioniert auch bei den acht Beispielen und bei XML-Importen. Klicke beim **TTL-Zähler mit LED** auf eine grüne Leitung für die Spannung, auf D1 für den LED-Strom oder im Modus **Logik messen** auf einen Zählerausgang. Ein zweiter Klick entfernt den Messpunkt.

Die Anordnung ist fest. Zoome mit dem Mausrad und ziehe die Ansicht zum Verschieben. Gleich benannte Leitungen gehören zum selben Netz, auch wenn sie getrennt gezeichnet sind. Eine verknüpfte KiCad-Zeichnung hat Vorrang.

### Beispielsimulationen

| Aufgabe | Beispiel |
|---|---|
| RC-Ladung und Fehlervergleich | [rc](examples/rc/simulation.yacs_sim) |
| Diode mit Ladungsmodell | [diode-rc](examples/diode-rc/simulation.yacs_sim) |
| Elektrisch belasteter CMOS-Inverter | [mixed](examples/mixed/simulation.yacs_sim) |
| TTL-Zähler mit LED | [counter](examples/counter/simulation.yacs_sim) |
| 74HC595 mit gemeinsamem Takt | [shift](examples/shift/simulation.yacs_sim) |
| Spannungsteiler | [divider](examples/divider/simulation.yacs_sim) |
| Digitales NAND-Gatter | [digital](examples/digital/simulation.yacs_sim) |
| Vier Gatter in einem IC | [quad](examples/quad/simulation.yacs_sim) |

## Ergebnisse speichern und öffnen

Für jeden Lauf legt das Programm automatisch einen eigenen Ordner unter `results/run-…/output` an. Fehlen dort Schreibrechte, verwendet YACS den lokalen Datenordner deines Benutzerkontos. Die Statusleiste zeigt den tatsächlichen Pfad. Wenn du die Ergebnisdateien an einem anderen Ort speichern möchtest, wähle vor dem Start **Einstellungen → Ausgabeordner wählen…** und gib einen leeren Ordner an. Die Auswahl gilt für den nächsten Lauf dieser Simulation. **Standardordner verwenden** hebt sie wieder auf.

Über **Ergebnisse öffnen…** kannst du später den Ordner mit der Datei `metadata.json` auswählen. Die Datei enthält den Status und den letzten bestätigten Simulationszeitpunkt. Analoge Messwerte stehen in `analog.csv`, digitale Signalwechsel in `digital.csv`. Eine Kopie der Simulationsdatei bleibt auch bei eigener Ordnerwahl unter `results/run-…/simulation.yacs_sim` erhalten.

Unter **Meldungen** und **Warnungen** findest du Hinweise und technische Details. Klicke auf eine Zeitangabe, um den Cursor dorthin zu setzen. **Simulationsprotokoll** öffnet das Simulationsprotokoll. **Schrittdiagnose** zeigt während und nach einem analogen Lauf in derselben Sitzung die versuchten Zeitschritte und Newton-Iterationen. Bei einem unerwarteten Abbruch prüfe zuerst `diagnostics.json` und `simulation.log` im Ergebnisordner.

## Modelle und Wahrheitstabellen

Unter **Modelleditor** kannst du Bibliotheken der aktuellen Simulation und zwei Beispiele direkt öffnen. Über **Modellbibliothek öffnen… → Ordner wählen…** prüft YACS Dateien mit den Endungen `.yacs_lib` und `.yacs_lib_toml` im gewählten Ordner. Die Liste zeigt nur gültige Modellbibliotheken mit den enthaltenen Namen. Simulationsdateien, Schaltungen und Ergebnisse bleiben ausgeblendet. Mit **Datei direkt öffnen…** kannst du eine Datei gezielt auswählen und bei Fehlern die technischen Details prüfen.

- Mit [analog.yacs_lib](examples/models/analog.yacs_lib) kannst du unter **Kennlinie** die Kurve und ihre Ableitung betrachten und die Stützpunkte bearbeiten.
- Öffne [digital.yacs_lib_toml](examples/models/digital.yacs_lib_toml) und wähle unter **Wahrheitstabelle** die Funktion **NAND2**. Die Tabelle zeigt für jede Kombination der Eingänge A und B den Ausgang Y. Neben `0` und `1` gibt es `X` (unbekannt) und `Z` (hochohmig). **Tabelle als CSV exportieren…** speichert alle Seiten der Tabelle.

Die Wahrheitstabelle unterstützt kombinatorische Ausdrücke und Tabellen mit bis zu acht Eingängen von jeweils einem Bit. Die Vorschau berücksichtigt auch gültige, noch nicht gespeicherte Änderungen im **Quelltext**.

## LTspice-Schaltplan simulieren

1. Wähle **Schaltung importieren…** und öffne eine LTspice-Datei (`.asc`). Du kannst die Datei auch ins Fenster ziehen.
2. Wähle einen leeren Projektordner. YACS übernimmt die Positionen, Leitungen und Netznamen und zeichnet die Bauteile mit eigenen Symbolen. Dafür brauchst du keine LTspice-Installation.
3. Klicke auf eine Leitung für die Spannung oder auf ein Bauteil bzw. einen Anschluss für den Strom. Klicke anschließend auf **▶ Simulation starten**.

Beim [Spannungsteiler](examples/ltspice/divider.asc) sollten am Ausgang 2,5 V anliegen. Beim [LED-Schalter](examples/ltspice/led.asc) kannst du direkt auf D1 klicken und den gepulsten LED-Strom verfolgen.

Unter **Modellzuordnung** siehst du die vereinfachten YACS-Modelle für Halbleiter. Die Typbezeichnung aus LTspice dient der Orientierung. YACS lädt keine Herstellermodelle. Das importierte NPN-Modell enthält eine Basis-Emitter-Kapazität von 20 pF für stabilere Schaltvorgänge. Der Import unterstützt einzelne Blätter und ausgewählte lokale `.asy`-Symbole. [Unterstützte Symbole und Grenzen](INPUT_FORMAT.md#8-ltspice-import)

## SPICE-Netzliste simulieren

1. Wähle auf der Startseite **Schaltung importieren…** oder ziehe eine Datei mit der Endung `.cir`, `.sp`, `.spice` oder `.net` ins Fenster. Im Arbeitsbereich gibt es auch die Schaltfläche **SPICE/LTspice importieren…**.
2. Wähle einen leeren Projektordner. YACS legt dort eine eigene Simulation an und zeigt den automatisch gezeichneten Schaltplan. Die Quelldatei bleibt unverändert.
3. Wähle bei Bedarf Messpunkte im Schaltplan und klicke auf **▶ Simulation starten**. Probiere das [RC-Beispiel](examples/spice/rc.cir) aus. Nach 1 ms sollte die Spannung am Ausgang etwa 3,16 V betragen.

Der Import unterstützt Transientensimulationen mit Widerständen, Kondensatoren und unabhängigen Spannungs- und Stromquellen (DC, PULSE, PWL, SIN). Einfache Dioden, NPN-Transistoren und NMOS werden über vereinfachte statische Modelle angenähert. Für nicht unterstützte Angaben wie Spulen, Unterschaltungen oder externe Bibliotheken meldet YACS die betreffende Zeile. [Unterstützte SPICE-Syntax](INPUT_FORMAT.md#7-spice-import)

## Schaltplan aus KiCad übernehmen

1. Wähle **Schaltung importieren…** und öffne einen Schaltplan (`.kicad_sch`) oder eine exportierte XML-Netzliste.
2. Wähle einen leeren Projektordner. Das Programm legt dort die Simulation an und öffnet sie.
3. Klicke im Schaltplan auf eine **Leitung** für die Spannung gegen Masse oder auf einen **Widerstand** für den Strom. Bei mehreren Anschlüssen wählst du den gewünschten Pin. Der Pfeil zeigt die positive Stromrichtung. Ein weiterer Klick entfernt die Messung. Die importierten Netzspannungen sind vorausgewählt. Mit **Alle abwählen** beginnst du mit einer eigenen Auswahl.
4. Prüfe die Simulation und klicke auf **▶ Simulation starten**. In der Ansicht **Geteilt** siehst du Schaltplan und Kurven zusammen. Ziehe am Trenner, um die Höhe zu ändern. Verschiebe den aktiven Zeitcursor oder wähle **Messwerte abspielen**, um die Messwerte im Schaltplan zu verfolgen.

Probier es mit dem [KiCad-Spannungsteiler](examples/kicad/divider.kicad_sch) aus. Klicke auf R1 und starte die Simulation. Am Ausgang liegen 2,5 V an, durch R1 fließen 2,5 mA.

- **Navigation** – Zoome mit dem Mausrad und verschiebe die Zeichnung durch Ziehen. **Blatt einpassen** zeigt das gesamte Blatt. Über die Blattliste oder einen Blattkasten wechselst du zu einem Unterblatt. **Bauteil suchen** findet auch Bauteile auf anderen Blättern.
- **ΔV** – Klicke zuerst auf die positive, dann auf die negative Messstelle. **Logik messen** wählt bei unterstützten Gattern den digitalen Zustand eines Pins aus.
- **Leitungen einfärben** – Die Leitungen zeigen die Messwerte am aktiven Cursor. Erneutes Anklicken stellt die KiCad-Farben wieder her. Ein Strich am Messpunkt bedeutet, dass für diesen Zeitpunkt kein Messwert vorliegt. Starte für neu hinzugefügte Kanäle einen weiteren Lauf.
- **Simulation speichern unter…** – Speichere deine Messauswahl und Differenzspannungen in der Simulationsdatei. Die Datei `kicad-view.json` neben `circuit.yacs_ckt` verweist auf den Originalschaltplan. Bei älteren oder aus XML erstellten Projekten kannst du über **KiCad → Schaltplan verknüpfen…** den passenden Schaltplan hinzufügen.

Ändere die Verdrahtung in KiCad. Öffne zum Aktualisieren die zugehörige Simulation und wähle **KiCad → Schaltung aktualisieren…** für den Schaltplan oder die XML-Netzliste. Prüfe die angezeigten Änderungen, bevor du die Schaltung ersetzt.

Für Schaltpläne wird `kicad-cli` benötigt. Setze bei Bedarf `KICAD_CLI` auf den vollständigen Programmpfad. XML-Exporte lassen sich direkt importieren. KiCad 10.0.3 ist getestet, KiCad 11 noch offen. Die [Modellzuordnung](INPUT_FORMAT.md#6-kicad-10-und-11) beschreibt die unterstützten Symbole.

**Optional mit KiCad 11** – **Aus KiCad 11 importieren (IPC)…** fragt den laufenden Editor nach dem gespeicherten Hauptblatt. Speichere zuvor alle Änderungen. Dafür benötigst du die aktivierte IPC-API und einen Python-Interpreter mit den [KiCad-Python-Bindings für den Schaltplaneditor](https://docs.kicad.org/kicad-python/schematic.html). Bei Bedarf setzt du `KICAD_PYTHON` auf dessen vollständigen Pfad. Die Netzliste erzeugt weiterhin `kicad-cli`. Der normale Dateiimport benötigt kein Python.

## Kommandozeile für Fortgeschrittene und Entwickler

Führe die folgenden Befehle im Projektordner aus. Die Startskripte akzeptieren auch den Pfad zu einer Simulationsdatei oder einem Ergebnisordner. Relative Pfade beziehen sich auf den Projektordner.

~~~powershell
.\start.bat examples\mixed\simulation.yacs_sim
~~~

~~~bash
./start.sh examples/digital/results
~~~

### Simulation prüfen, starten und Ergebnisse öffnen

Jeder Lauf benötigt einen neuen oder leeren Zielordner. Der letzte Befehl gibt die Wahrheitstabelle für NAND2 als CSV aus.

~~~powershell
cargo run -- check examples/mixed/simulation.yacs_sim
cargo run -- run examples/mixed/simulation.yacs_sim --out results/inverter
cargo run -p yacs-gui -- results/inverter
cargo run -- vectors examples/models/digital.yacs_lib_toml NAND2
~~~

### LTspice-Schaltplan importieren und simulieren

~~~powershell
cargo run -- import examples/ltspice/divider.asc --out results/lt-divider
cargo run -- run results/lt-divider/simulation.yacs_sim --out results/lt-divider/lauf1
~~~

### SPICE-Netzliste importieren und simulieren

~~~powershell
cargo run -- import examples/spice/rc.cir --out results/spice-rc
cargo run -- run results/spice-rc/simulation.yacs_sim --out results/spice-rc/lauf1
~~~

### KiCad-Projekt importieren und aktualisieren

~~~powershell
cargo run -- import examples/kicad/hierarchy.kicad_sch --out results/platine
cargo run -- run results/platine/simulation.yacs_sim --out results/platine/lauf1
cargo run -- refresh examples/kicad/hierarchy.xml results/platine
~~~

### Programm erstellen und manuell starten

Nach Änderungen am Quellcode aktualisiert `cargo build --release --locked -p yacs-gui` die Oberfläche. Unter Windows kannst du auch den gesamten Arbeitsbereich erstellen und die Programmdatei direkt starten.

~~~powershell
cargo build --release --workspace --locked
.\target\release\yacs-gui.exe examples\counter\simulation.yacs_sim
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
