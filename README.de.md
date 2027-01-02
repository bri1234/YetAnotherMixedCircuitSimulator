# YetAnotherCircuitSim

[Englische Version](README.md)

YetAnotherCircuitSim simuliert analoge und digitale Schaltungen im Zeitverlauf. Am Beispiel eines TTL-Zählers mit RC-Reset, Transistor und LED kannst du den Verlauf der Spannungen und die Schaltvorgänge verfolgen. Der Simulator ist in Rust geschrieben und bietet eine Desktop-Oberfläche auf Deutsch und Englisch sowie eine Kommandozeile.

## Schnellstart unter Windows und Linux

- **Windows** – Doppelklicke im Projektordner auf [start.bat](start.bat).
- **Linux** – Starte [start.sh](start.sh) in einer grafischen Sitzung. Wenn dein Dateimanager das Skript als Text öffnet, führe im Projektordner `bash start.sh` aus.

Beim ersten Start erstellt Cargo das Programm, falls es noch fehlt. Dafür brauchst du eine Rust-Toolchain mit Cargo und einen nativen Linker. Danach verwenden die Startskripte die vorhandene Programmdatei.

1. Klicke auf der Startseite auf **▶ Beispiel ausprobieren – TTL-Zähler mit LED**. YACS prüft die Schaltung, simuliert 1 µs und zeigt die Messkurven.
2. Klicke auf **Messkanäle (9)**, um die Signalliste mit den Kurvenfarben zu öffnen. Klicke auf ein Signal, um seine Kurve sofort ein- oder auszublenden. Wähle bei Bedarf eine andere **Dauer** und klicke auf **▶ Simulieren** oder drücke **F5**.
3. Wähle Cursor **A** oder **B** und klicke ins Diagramm. Jede Kurve zeigt beide Messwerte direkt neben ihrem Namen. Mit **×** neben dem Kurvennamen blendest du die Kurve aus. Mit **Alle ausblenden** über dem Diagramm entfernst du alle Kurven aus der Ansicht. Die aufgezeichneten Messwerte bleiben erhalten. Unter **Messkanäle** kannst du sie wieder einblenden. Bewege den Mauszeiger zum gewünschten Zeitpunkt und drehe das Mausrad nach oben zum Hineinzoomen oder nach unten zum Herauszoomen. Mit gedrückter rechter Maustaste verschiebst du den Ausschnitt. Ziehe mit der mittleren Maustaste oder mit **Umschalt + linker Maustaste** über den gewünschten Zeitbereich. Beim Loslassen vergrößert YACS den Bereich für alle Kurven. **Esc** bricht die Auswahl ab. Ein Doppelklick mit links zeigt den gesamten Zeitraum und lässt die Cursor an ihren Messpunkten. **Zeitachse zurücksetzen** (bei wenig Platz **Einpassen**) zeigt den ganzen Verlauf und setzt die Cursor auf 25 % und 75 % der Simulationsdauer.

Über **Ansicht → Startseite** kommst du zurück. Unter **Hilfe → Einführung starten** kannst du die sechs Schritte einzeln ausprobieren. Unter **Bearbeiten → Programmeinstellungen…** wählst du die Sprache, das Design und die Seite der Messkanäle. Dort kannst du auch die letzte Simulation beim Programmstart öffnen lassen. Sprache und Design folgen zunächst den Systemeinstellungen. In der englischen Oberfläche führt **Edit → Application settings… → Deutsch → OK** zurück.

**Übernehmen** aktiviert die Änderungen und lässt den Dialog offen. **OK** übernimmt die Änderungen und schließt den Dialog. **Abbrechen** oder **Esc** verwirft die Änderungen seit dem letzten Übernehmen. Über **Ansicht → Messkanäle** blendest du die Seitenleiste im Arbeitsbereich ein oder aus.

Mit **Strg+O** öffnest du eine Simulation, mit **Strg+Umschalt+S** speicherst du sie unter einem neuen Namen. **F5** startet die Simulation. **F1** öffnet die Hilfe in einem eigenen Fenster.

## Eigene Simulation starten

1. Klicke auf **Simulation öffnen…** und wähle eine Datei mit der Endung `.yacs_sim` aus. Alternativ kannst du die Datei in das Fenster ziehen. Unter **Beispiele erkunden** findest du acht vorbereitete Schaltungen.
2. Klicke auf **Messkanäle**, um die Seitenleiste zu öffnen. Mit **×** schließt du sie wieder. Suche nach dem Namen eines Signals oder Bauteils und wähle die gewünschten Kanäle aus. **Auswahl zurücksetzen** stellt die in der Simulationsdatei gespeicherte Auswahl wieder her. Die Häkchen steuern nur die Anzeige. Standardmäßig zeichnet die Simulation alle verfügbaren Spannungen, Pinströme und Logiksignale auf. Du kannst die Anzeige vor, während und nach dem Lauf ändern. Die Zahl in Klammern gibt an, wie viele Messkanäle eingeblendet sind.
3. Gib oben bei **Dauer** eine positive Zahl ein und wähle daneben die Einheit (ps, ns, µs, ms, s, Minuten oder Stunden). Dezimalkomma und Dezimalpunkt sind möglich. Minuten und Stunden werden als Sekunden gespeichert. Über **⚙ Einstellungen** (bei wenig Platz **⚙**) erreichst du Solver, Signalaufzeichnung und Ausgabeordner. **Max. Schrittweite automatisch** begrenzt die Schrittweite auf ein Hundertstel der Dauer oder den kleineren Vorgabewert, soweit die Mindest- und Anfangsschritte dies erlauben. Unter **Solver-Einstellungen** kannst du das Verfahren und die Toleranzen einstellen.
4. Klicke auf **▶ Simulieren**. Die Prüfung erfolgt automatisch. **Simulation → Simulation prüfen** prüft ohne Start. Mit **Simulation speichern unter…** kannst du eine eigene `.yacs_sim`-Datei anlegen. Mit **Pausieren**, **Fortsetzen** und **Simulation abbrechen** steuerst du den Lauf.

### Arbeitsbereich und Messkurven

Vor dem ersten Lauf nutzt der Schaltplan die ganze Arbeitsfläche. Sobald Messdaten vorliegen, stehen rechts in der Werkzeugleiste und unter **Ansicht** vier Anordnungen zur Verfügung.

- **Plan links** zeigt den Schaltplan neben den Messkurven.
- **Plan oben** gibt den Kurven die volle Breite.
- **Nur Kurven** und **Nur Schaltplan** nutzen jeweils die gesamte Arbeitsfläche.

Ziehe den Trenner zum Anpassen der Größe. Ein Doppelklick stellt die Standardaufteilung mit rund zwei Dritteln für die Kurven wieder her. Standardmäßig steht der Schaltplan links neben den Kurven. YACS merkt sich die Aufteilungen. Bei **Nur Schaltplan** öffnet die Auswahl eines Signals nach dem Lauf auch das Diagramm. Bei wenig Platz zeigt die Werkzeugleiste nur die Symbole. Halte den Mauszeiger darüber, um die Beschriftung zu lesen.

Die Messkanäle sind nach Spannungen, Strömen und digitalen Signalen gruppiert. Die Angabe **3/15** bedeutet, dass drei von 15 verfügbaren Kanälen eingeblendet sind. Die Seitenleiste merkt sich, welche Gruppen du zuklappst. Die Suche zeigt auch Treffer in zugeklappten Gruppen. Die Sortierung der Liste lässt Reihenfolge und Farben im Diagramm unverändert.

**Kurven zusammen anzeigen** – Ziehe den farbigen Namen einer analogen Kurve in ein anderes Diagramm. Die grüne Umrandung zeigt das Ziel. Lässt du den Namen an der grünen Linie zwischen zwei Diagrammen oder am oberen oder unteren Rand los, erhält die Kurve dort ein eigenes Diagramm. Ein Rechtsklick auf den Namen bietet dieselben Möglichkeiten. Kurven gleicher Einheit teilen sich eine Skala. Bei gemischten Kurven liest du Spannungen links und Ströme rechts ab. Mit **×** blendest du nur die jeweilige Kurve aus. Beim Wiedereinblenden kehrt sie in ihre Gruppe zurück. Die Anordnung wird mit der Simulation gespeichert. Der vorige Lauf folgt der Gruppierung in eigenen Diagrammen. Digitalsignale und Busse bleiben einzeln.

**Datenbus erstellen** – Klicke neben **Digitale Signale** auf **+ Bus**. Beim Zähler sind `U1.Q0` bis `U1.Q3` bereits als `U1.Q[3:0]` ausgewählt. Klicke auf **Erstellen** oder wähle selbst 2 bis 64 Einzelsignale aus. Oben steht Bit 0 (LSB). Ziehe die Bits in die gewünschte Reihenfolge oder wähle **Reihenfolge umkehren**. Unter **Datenbusse** kannst du für jeden Bus zwischen **Bin**, **Hex** und **Dez** wechseln. Ein Rechtsklick auf den Bus öffnet die Befehle zum Bearbeiten und Löschen. Im Diagramm zeigt eine Stufenkurve den vorzeichenlosen Buswert über den gesamten Wertebereich (bei 4 Bit von 0 bis 15). Wenn Platz ist, steht der Wert an der Stufe. Bei X oder Z erscheint das Bitmuster in einem farbigen Band. Die einzelnen Signale bleiben unabhängig einblendbar. Ein Bus nutzt vorhandene Aufzeichnungen und wird mit der Simulation gespeichert.

Die Titelleiste zeigt den Projektnamen. Den vollständigen Dateipfad siehst du, wenn du den Mauszeiger über den Simulationsstatus bewegst. Öffne **Ansicht → Eigenschaften** und suche unter **Bauteile und Anschlüsse** nach Bezeichnung, Modell oder Wert. Klicke auf ein Bauteil, um darunter seine Werte und Anschlüsse zu sehen. Bei Bauteilen mit Bibliotheksmodell öffnet ein Rechtsklick im Schaltplan oder in der Liste die Auswahl zwischen **Eigenschaften** und **Modell bearbeiten…**. Der Modelleditor springt direkt zur Kennlinie oder zur Modelldefinition im Quelltext. Änderungen an einer Bibliothek gelten für alle Schaltungen, die sie verwenden. Mit **Im Schaltplan zeigen** springst du zum Bauteil. Die Messkanäle und die Eigenschaften lassen sich unter **Ansicht** ausblenden. Bei schmalen Fenstern wechseln sich beide Seitenleisten ab.

**Cursor ablesen** – Oben im Diagramm stehen die Zeiten von A und B, die Zeitdifferenz Δt und die Frequenz 1/|Δt|. Die farbigen Punkte zeigen, wo A (gelb) und B (blau) die jeweilige Kurve schneiden. Bei analogen Signalen zeigt Δ die Differenz B − A in Volt oder Ampere. Bei digitalen Signalen siehst du die beiden Zustände. Ein Strich bedeutet, dass kein Wert verfügbar ist oder sich keine Differenz angeben lässt. Mit **Y-Hilfslinien** blendest du horizontale Linien auf Höhe der Messwerte ein.

Nach einem weiteren Lauf zeigt **Ansicht → Mit vorigem Lauf vergleichen** die passenden Signale des vorigen abgeschlossenen Laufs unter den aktuellen Kurven. Beide verwenden dieselbe Zeitachse. Jede Kurve hat eine eigene Werteskala und zeigt die Cursorwerte des zugehörigen Laufs.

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

## Speicherplatz für die Aufzeichnung sparen

Öffne vor dem Start **Simulationseinstellungen… → Signalaufzeichnung**. Wähle **Nur ausgewählte Signale aufzeichnen** und entferne die Häkchen bei den Signalen, die du nicht brauchst. Für wenige Signale wähle **Alle abwählen**, suche dann die gewünschten Signale und hake mindestens eines an. Bestätige mit **OK**.

Die Auswahl gilt ab dem nächsten Lauf. Mit **Simulation speichern unter…** speicherst du sie in der Simulationsdatei. Unter **Messkanäle** kannst du aufgezeichnete Kurven jederzeit ein- und ausblenden. Fehlt ein Signal, aktiviere es in den Simulationseinstellungen oder wähle **Alle Signale aufzeichnen** und starte einen neuen Lauf.

## Ergebnisse speichern und öffnen

Für jeden Lauf legt das Programm automatisch einen eigenen Ordner unter `results/run-…/output` an. Fehlen dort Schreibrechte, verwendet YACS den lokalen Datenordner deines Benutzerkontos. Die Statusleiste zeigt den tatsächlichen Pfad. Wenn du die Ergebnisdateien an einem anderen Ort speichern möchtest, wähle vor dem Start **Simulationseinstellungen… → Ausgabeordner wählen…** und gib einen leeren Ordner an. Die Auswahl gilt für den nächsten Lauf dieser Simulation. **Standardordner verwenden** hebt sie wieder auf.

Über **Ergebnisse öffnen…** kannst du später den Ordner mit der Datei `metadata.json` auswählen. Die Datei enthält den Status und den letzten bestätigten Simulationszeitpunkt. Analoge Messwerte stehen in `analog.csv`, digitale Signalwechsel in `digital.csv`. Eine Kopie der Simulationsdatei bleibt auch bei eigener Ordnerwahl unter `results/run-…/simulation.yacs_sim` erhalten.

Unter **Meldungen** und **Warnungen** findest du Hinweise und technische Details. Klicke auf eine Zeitangabe, um den Cursor dorthin zu setzen. Neben dem **Simulationsprotokoll** zeigt **Laufstatistik** nach dem Lauf die Berechnungsdauer, simulierte Zeit, Schrittweiten, Schrittzahlen, Newton-Iterationen, Konvergenzfehler und digitalen Ereignisse. Ein weiterer Klick schließt die Statistik. **Ansicht → Schrittdiagnose** blendet während und nach einem analogen Lauf in derselben Sitzung die Schrittweiten, Newton-Iterationen und verworfenen Schritte über den Messkurven ein.

Die Anwendung aktualisiert selbst gestartete Simulationen automatisch. Wenn ein anderes Programm die Ergebnisdateien geändert hat, kannst du sie über **Datei → Ergebnisse neu laden** erneut einlesen. Bei einem unerwarteten Abbruch prüfe zuerst `diagnostics.json` und `simulation.log` im Ergebnisordner.

## Modelle und Wahrheitstabellen

**Werkzeuge → Modelleditor** öffnet ein eigenes Fenster. Dort kannst du mit **Strg+O** eine Modellbibliothek auswählen und mit **Strg+S** speichern. Unter **In dieser Simulation verwendet** kannst du die Bibliotheken der aktuellen Simulation direkt öffnen. Die Auswahl bleibt beim Bearbeiten als Menü erreichbar. Über **Modellbibliothek öffnen… → Ordner wählen…** prüft YACS Dateien mit den Endungen `.yacs_lib` und `.yacs_lib_toml` im gewählten Ordner. Die Liste zeigt nur gültige Modellbibliotheken mit den enthaltenen Namen. Simulationsdateien, Schaltungen und Ergebnisse bleiben ausgeblendet. Mit **Datei direkt öffnen…** kannst du eine Datei gezielt auswählen und bei Fehlern die technischen Details prüfen.

- Mit [analog.yacs_lib](examples/models/analog.yacs_lib) kannst du unter **Kennlinie** die Kurve und ihre Ableitung betrachten und die Stützpunkte bearbeiten.
- Öffne [digital.yacs_lib_toml](examples/models/digital.yacs_lib_toml) und wähle unter **Wahrheitstabelle** die Funktion **NAND2**. Die Tabelle zeigt für jede Kombination der Eingänge A und B den Ausgang Y. Neben `0` und `1` gibt es `X` (unbekannt) und `Z` (hochohmig). **Tabelle als CSV exportieren…** speichert alle Seiten der Tabelle.

Die Wahrheitstabelle unterstützt kombinatorische Ausdrücke und Tabellen mit bis zu acht Eingängen von jeweils einem Bit. Die Vorschau berücksichtigt auch gültige, noch nicht gespeicherte Änderungen im **Quelltext**.

## LTspice-Schaltplan simulieren

1. Wähle **Schaltung importieren…** und öffne eine LTspice-Datei (`.asc`). Du kannst die Datei auch ins Fenster ziehen.
2. Wähle einen leeren Projektordner. YACS übernimmt die Positionen, Leitungen und Netznamen und zeichnet die Bauteile mit eigenen Symbolen. Dafür brauchst du keine LTspice-Installation.
3. Klicke auf eine Leitung für die Spannung oder auf ein Bauteil bzw. einen Anschluss für den Strom. Klicke anschließend auf **▶ Simulieren**.

Beim [Spannungsteiler](examples/ltspice/divider.asc) sollten am Ausgang 2,5 V anliegen. Beim [LED-Schalter](examples/ltspice/led.asc) kannst du direkt auf D1 klicken und den gepulsten LED-Strom verfolgen.

Unter **Modellzuordnung** siehst du die vereinfachten YACS-Modelle für Halbleiter. Die Typbezeichnung aus LTspice dient der Orientierung. YACS lädt keine Herstellermodelle. Das importierte NPN-Modell enthält eine Basis-Emitter-Kapazität von 20 pF für stabilere Schaltvorgänge. Der Import unterstützt einzelne Blätter und ausgewählte lokale `.asy`-Symbole. [Unterstützte Symbole und Grenzen](INPUT_FORMAT.md#8-ltspice-import)

## SPICE-Netzliste simulieren

1. Wähle auf der Startseite **Schaltung importieren…** oder ziehe eine Datei mit der Endung `.cir`, `.sp`, `.spice` oder `.net` ins Fenster. Über **Datei → SPICE/LTspice importieren…** kannst du den Dateityp direkt auswählen.
2. Wähle einen leeren Projektordner. YACS legt dort eine eigene Simulation an und zeigt den automatisch gezeichneten Schaltplan. Die Quelldatei bleibt unverändert.
3. Wähle bei Bedarf Messpunkte im Schaltplan und klicke auf **▶ Simulieren**. Probiere das [RC-Beispiel](examples/spice/rc.cir) aus. Nach 1 ms sollte die Spannung am Ausgang etwa 3,16 V betragen.

Der Import unterstützt Transientensimulationen mit Widerständen, Kondensatoren und unabhängigen Spannungs- und Stromquellen (DC, PULSE, PWL, SIN). Einfache Dioden, NPN-Transistoren und NMOS werden über vereinfachte statische Modelle angenähert. Für nicht unterstützte Angaben wie Spulen, Unterschaltungen oder externe Bibliotheken meldet YACS die betreffende Zeile. [Unterstützte SPICE-Syntax](INPUT_FORMAT.md#7-spice-import)

## Schaltplan aus KiCad übernehmen

1. Wähle **Schaltung importieren…** und öffne einen Schaltplan (`.kicad_sch`) oder eine exportierte XML-Netzliste.
2. Wähle einen leeren Projektordner. Das Programm legt dort die Simulation an und öffnet sie.
3. Klicke im Schaltplan auf eine **Leitung** für die Spannung gegen Masse oder auf einen **Widerstand** für den Strom. Bei mehreren Anschlüssen wählst du den gewünschten Pin. Der Pfeil zeigt die positive Stromrichtung. Ein weiterer Klick entfernt die Messung. Die importierten Netzspannungen sind vorausgewählt. Mit **Alle abwählen** beginnst du mit einer eigenen Auswahl.
4. Klicke auf **▶ Simulieren**. Wähle **Plan links** oder **Plan oben**. In der kompakten Ansicht findest du die Messwerkzeuge und die Wiedergabe im Menü des Schaltplans. Verschiebe den aktiven Zeitcursor oder wähle **Messwerte abspielen**, um die Messwerte im Schaltplan zu verfolgen.

Probier es mit dem [KiCad-Spannungsteiler](examples/kicad/divider.kicad_sch) aus. Klicke auf R1 und starte die Simulation. Am Ausgang liegen 2,5 V an, durch R1 fließen 2,5 mA.

- **Navigation** – Zoome mit dem Mausrad und verschiebe die Zeichnung durch Ziehen. **Blatt einpassen** zeigt das gesamte Blatt. Über die Blattliste oder einen Blattkasten wechselst du zu einem Unterblatt. **Bauteil suchen** findet auch Bauteile auf anderen Blättern.
- **Werkzeugleiste** – **V/A** ist beim Öffnen aktiv. Klicke auf eine Leitung für die Spannung oder auf einen Anschluss für den Strom. **↖** oder **Esc** wechselt zur Auswahl und verwirft eine noch nicht abgeschlossene Differenzmessung. In der Auswahl öffnet ein Klick auf ein Bauteil seine Eigenschaften. Bei wenig Platz findest du weitere Funktionen im Menü **Schaltplan**. Dort stehen nur Befehle, die in der Werkzeugleiste fehlen.
- **Bauteilspannung** – Halte **Umschalt** über einem zweipoligen Bauteil gedrückt, um **+** und **−** zu sehen. Mit **Umschalt + Linksklick** oder einem **Mittelklick** blendest du die Spannung ein oder aus. `U(R1)` zeigt die Spannung von p nach n, `U(D1)` von der Anode zur Kathode. Die Auswahl der einzelnen Knotenspannungen bleibt erhalten. Sind die benötigten Spannungen bereits aufgezeichnet, geht das auch nach dem Lauf.
- **ΔV** – Klicke zuerst auf die positive, dann auf die negative Messstelle. Beide können Leitungen oder Anschlüsse sein. Masse zählt als 0 V. **0/1** (Logik messen) wählt bei unterstützten Gattern den digitalen Zustand eines Pins aus.
- **Leitungen einfärben** – Die Leitungen zeigen die Messwerte am aktiven Cursor. Erneutes Anklicken stellt die KiCad-Farben wieder her. Ein Strich am Messpunkt bedeutet, dass für diesen Zeitpunkt kein Messwert vorliegt. Fehlt das Signal im Ergebnis, aktiviere seine Aufzeichnung und starte einen neuen Lauf.
- **Simulation speichern unter…** – Speichere deine Messauswahl und Differenzspannungen in der Simulationsdatei. Die Datei `kicad-view.json` neben `circuit.yacs_ckt` verweist auf den Originalschaltplan. Bei älteren oder aus XML erstellten Projekten kannst du über **Werkzeuge → KiCad → Schaltplan verknüpfen…** den passenden Schaltplan hinzufügen.

Ändere die Verdrahtung in KiCad. Öffne zum Aktualisieren die zugehörige Simulation und wähle **Werkzeuge → KiCad → Schaltung aktualisieren…** für den Schaltplan oder die XML-Netzliste. Prüfe die angezeigten Änderungen, bevor du die Schaltung ersetzt.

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
