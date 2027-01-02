# Umsetzung und Annahmen

Dieses Protokoll trennt die getesteten Funktionen von den Zielen im [Konzept](KONZEPT.md). Die Reihenfolge folgt den Abhängigkeiten. Teilstände sind ausdrücklich gekennzeichnet.

## M0 – Basis

- Rust 2024, Bibliothek und CLI im selben Cargo-Paket. Die CLI versteht `cargo run -- check examples/divider/simulation.yacs_sim` und `cargo run -- run examples/divider/simulation.yacs_sim --out results/erster-lauf`. Für jeden Lauf einen leeren oder neuen Ordner verwenden.
- Die Prüfung liest JSON und TOML mit eingebetteten Schemas, prüft Modell-, Pin- und Signalverweise. Der erste reale Lauf liefert am Spannungsteiler 2,5 V und 2,5 mA. Die Daten in `examples/*/results` bleiben unveränderte Sollwerte.
- KiCad 10.0.3 ist lokal vorhanden. KiCad 11 und ngspice sind nicht im Suchpfad. Vergleiche mit diesen Werkzeugen werden nur bei tatsächlicher Ausführung als geprüft gewertet.

## M1 – Lineare Transienten

Implizites Euler mit Schrittverdopplung, DC-, Puls- und PWL-Quellen. Der Referenzsolver skaliert Zeilen und pivotiert. Kondensatorströme sind eigene Unbekannte. Getestet werden die gesamte RC-Kurve, unveränderte Schrittzahl bei Rasterwechsel, schwebende Schaltung und Budgetabbruch.

## M2 – Kennlinien und nichtlineare Schritte

PCHIP, lineare Kennlinien, Ladungstabellen und Endtangenten sind implementiert. Die Iteration prüft skalierte Residuen und Korrekturen und halbiert bei Bedarf die Dämpfung. Tests umfassen die Vierpunktkennlinie, den stationären Grenzwert 589,90 mV und einen gepulsten Einweggleichrichter. Extrapolationen an akzeptierten Punkten werden je Bauteil in den Diagnosen zusammengefasst. Die Historie der Rechenversuche steht in der GUI während der Sitzung zur Verfügung.

## M3 – Digitale Logik

Die Ereignissimulation verarbeitet die NAND-Referenz, Zustands- und Wahrheitstabellen, Ausdrücke und Zähler. Die Warteschlange ist pro Treiber organisiert, die Suche nach dem nächsten Ereignis ist linear. Die erste Version optimiert für kleine Schaltungen. Die Logik erkennt widersprüchliche Treiber und die gleichzeitige Freigabe am D-Flipflop. Zustandsregeln verbinden die Ergebnisse bei mehrdeutigen Flanken. Für Zähler und Register ist die Behandlung mehrdeutiger Flanken noch eingeschränkt. Absteigende Busbereiche werden geprüft. Die vollständige statische Breitenprüfung arithmetischer Ausdrücke bleibt offen.

## M4 – Kopplung

Die beiden 5-V-Profile unter `examples/models/families.yacs_lib` sind illustrative Näherungen. Es gibt keine Garantie für Strombelastbarkeit oder Timing realer ICs. Der DC-Start verwendet einen vorläufigen LOW-Treiber und löst die Kopplung bis zum stabilen Zustand. Rückgekoppelte Oszillatoren benötigen ggf. eine Initialspannung. Verifiziert sind CMOS-Pulsfolge, zwei Lastkennlinien, Tristate, Open Collector mit Pull-up und ein rückgekoppelter Schmitt-Trigger.

Die Flankenerkennung prüft beide Hälften eines gültigen Analogschritts. Der zuletzt übernommene Logikpegel bestimmt die nächste mögliche Schaltrichtung. Erkennung und Übernahme verwenden dieselbe Toleranz von 10 nV. Die Simulation interpoliert den Schaltzeitpunkt und prüft höchstens drei kürzere Schritte. Bei numerischen Problemen oder erreichten Grenzen wertet sie den Logikpegel am Ende des letzten gültigen Schritts mit erkanntem Schwellendurchgang aus und meldet `THRESHOLD_FALLBACK`. Der Schaltzeitpunkt kann sich dadurch verschieben. Sehr kurze Pulse zwischen Stützstellen können unentdeckt bleiben. Die Fehlergrenzen für den Analogschritt gelten weiterhin.

## M5 – Demonstrator

Neue Aufträge unter `examples/counter` und `examples/quad`. Die Aufteilung eines Gehäuses erzeugt Instanzen U1A bis U1D, deren Signalnamen auch zur Messung dienen. Der erste TTL-Zähler ist ein generischer vierstelliger Binärzähler. Die vereinfachten Transistor- und LED-Kennlinien dienen der Funktionsprüfung. Bei 1 µs ergibt sich Zählerstand 4. Die Referenzschaltung enthält keine Bauteiltoleranzen oder Temperaturabhängigkeit. Bei Treiberflanken vermeidet die Zusammenfassung numerisch identischer Grenzen extrem kleine Restschritte.

## K1 – KiCad-Import, Teilabnahme

- CLI: `cargo run -- import examples/kicad/divider.kicad_sch --out results/import` oder dieselbe Eingabe mit `.xml`. Der Pfad zur KiCad-CLI lässt sich über `KICAD_CLI` setzen. Der automatisch erzeugte Auftrag misst alle Netze während 1 ms. Über `cargo run -- refresh examples/kicad/divider.xml results/import` wird die erzeugte circuit.yacs_ckt ersetzt. Änderungen an dieser Datei werden dabei überschrieben. simulation.yacs_sim bleibt erhalten.
- KiCad 10.0.3 wurde am mitgelieferten Schaltplan getestet. Die XML- und CLI-Varianten liefern dieselbe Verdrahtung, der simulierte Ausgang hat 2,5 V. Der Schaltplan `examples/kicad/hierarchy.kicad_sch` mit zwei Unterblättern wurde ebenfalls in KiCad 10.0.3 gespeichert und exportiert. Die beiden Vierfach-NANDs ergeben acht getrennte Ausgänge auf 5 V. KiCad 11 fehlt lokal, daher ist die Abnahme für diese Version offen.
- Die [Zuordnung](INPUT_FORMAT.md#6-kicad-10-und-11) unterstützt R, C, V, I, zwei NAND-Gehäuse, Dioden, LED und explizite Pinfolgen für NPN, NMOS, Komparator und OPV. Änderungen werden gegen die letzte Importbasis geprüft. Bei Mehrdeutigkeiten bricht der Import ab. Für zusätzliche Bibliotheken ist bei Bedarf ein neuer Import in einen leeren Ordner erforderlich.

## M6 – Skalierung und Vergleich

- Unter 64 Unbekannten rechnet die dichte Matrix, ab 64 mit dünnbesetzten Zeilen. Der Leitertest vergleicht beide Wege. Die Grenze ist eine erste Annahme. Der Zeilensolver hat noch keine optimierte Füllungsreduktion.
- RC-Vergleich (1 kΩ, 1 µF, 5 V, ungeladen, 5 ms). Maximale Abweichungen zur Exponentialfunktion auf dem jeweiligen Ausgaberaster, kein Geschwindigkeitsvergleich.
  - Backward Euler mit Schrittverdopplung, 501 Rasterpunkte, 2,0832 mV.
  - BDF2 mit Euler-Start, 138 adaptive Werte, 0,20094 mV. Kompression auf 65 Werte. Die Rekonstruktion aller gespeicherten Kanäle liegt an den ursprünglichen Zeitpunkten innerhalb 1 mV und 1 µA.
  - ngspice 46 aus KiCad 10.0.3, 114 Werte, 0,36061 mV. Aufruf unter Windows mit `python tools/compare_rc.py target/debug/yacs.exe "C:\Program Files\KiCad\10.0\bin\ngspice.dll"`. Die DLL meldete eine fehlende spinit-Datei. Der einfache RC-Lauf ohne externe Modelle war erfolgreich.
- Die absichtlich schwebende Schaltung, das ausgeschöpfte Schrittbudget und die Nullzeitschleife enden kontrolliert mit Fehler. NMOS und OPV sind vereinfachte Makromodelle. Der [Vergleichsbericht](VERGLEICH.md) ergänzt Laufzeit, Speicherbedarf und einen Vergleich des Inverters mit ngspice und XSPICE. Originalschaltungen des Anwenders fehlen. Aus dem RC-Test folgt keine allgemeine Stabilitätsaussage.

## M7 – Zusammengesetzte Logik

- Testmodell HC595_demo mit idealen Digitalpins, bis 64 Bit, absteigenden Ausschnitten und zwei kaskadierten ICs. Der Speicher liest den alten Schiebeinhalt. Tests decken gemeinsamen Takt, Freigabe und Zeitverletzungen ab. Die Werte sind illustrativ. Es liegt kein abgeglichenes Herstellerdatenblatt vor.
- Zeitprüfungen überwachen ein explizites Daten-/Taktpaar je digitalem Modell. Bei Verstößen gibt es eine Warnung. Keine statistische Metastabilität. Tristate-Blöcke dienen als letzte Stufe. Keine beliebig tiefe Rekursion von Teil-ICs.
- `cargo run -- vectors examples/models/digital.yacs_lib_toml NAND2` erzeugt kombinatorische CSV-Testvektoren für bis zu acht einbitige Eingänge. Sequenzielle Referenzfolgen sind eigenständige Tests. Die optionale Eingabehilfe für PDF-Datenblätter bleibt offen.

## G1 – Signalansicht

- `cargo run -p yacs-gui` öffnet die NAND-Musterdaten. Alternativ einen Ergebnisordner als Argument angeben. Auswahl links, Cursor A/B per Klick oder Ziehen, Zoom per Mausrad, Verschieben per rechter Maustaste. Digitalwerte können nach Ereignisrunde und Basis gelesen werden.
- Die Anzeige verdichtet nur sichtbare Werte. Die vollständigen Daten verbleiben im Arbeitsspeicher. Eine Million Stichproben mit Einzelspitze, die Beispielverzögerung 1 ns, die Teilerspannung und das Zeichnen im virtuellen egui-Kontext sind getestet. Analoge Zwischenwerte sind markiert. Nicht in den CSV-Daten erkennbare Sprünge lassen sich nicht rekonstruieren.

## G2 – Steuerung und Live-Diagnose

- Aufträge lassen sich als Dateiparameter oder über „Auftrag“ laden und für den nächsten Lauf ändern. Die GUI legt pro Start unter `results/run-…` eine Auftragskopie mit absolutem Schaltungspfad und den Ordner `output` an. Schaltung und Bibliotheken sind im laufenden Worker eingefroren. Für eine spätere Reproduktion müssen die referenzierten Quelldateien erhalten bleiben.
- Pausen werden an einer sicheren Grenze bestätigt. Bei langsamer Anzeige können bis zu 256 akzeptierte Schritte bis zur nächsten Dateifreigabe vergehen. Der Test mit dem gemischten Inverter bestätigt identische CSV-Dateien nach der Pause sowie lesbare Daten nach Abbruch.
- Das Diagnosefeld zeigt pro analogem Versuch Schrittweite, gesamte Newton-Iterationen und verworfene Versuche mit Grund. Diese Daten bleiben nur in der Sitzung im Speicher. Große Läufe können dafür zusätzlichen Speicher benötigen. Meldungen ohne zugeordnete Knoten oder Bauteile können nur zeitlich markiert werden.
- Die KiCad-Schaltflächen verwenden denselben Import wie die CLI. Bei Aktualisierung zeigt die GUI eine Änderungsliste vor dem Ersetzen an.

## G3 – Modelleditor

- JSON und TOML können als Text bearbeitet werden. Kennlinien lassen sich per Tabellenwert oder Ziehen der Punkte mit Übernahme beim Loslassen ändern. Die Vorschau zeigt Strom bzw. Ladung und Ableitung in SI-Einheiten. Tabellenindizes zählen ab null.
- Getestet sind alle Beispielbibliotheken, die Ablehnung einer doppelten Spannung mit `points[3]`, Rückgängig, atomisches Speichern und unveränderte Kennlinie samt Ableitung nach erneutem Laden. Eine externe Dateiänderung blockiert das Ersetzen.
- Die Quelltextansicht erhält Kommentare. Die Tabellenansicht serialisiert neu und verwirft dabei TOML-Kommentare. Die lokale Prüfung kann Verweise auf separate Bibliotheken erst beim Laden eines Auftrags vollständig auflösen.

## Zusätzliche Abnahme der Stabilität

- Die Entladung liefert mit einem großen Euler-Schritt 1/11 V. Bei halbierter fester Schrittweite passen die Fehlerquotienten zu 2 für Euler und 4 für BDF2. Das belastete RC-Glied mit Schwellwert bei 2,5 V meldet genau eine Flanke bei 693,784 µs. Die Abweichung vom idealen Zeitpunkt liegt unter 2 µs.
- Ein Fortschrittswächter unterbricht bei 4096 nahezu wirkungslosen Schritten. Das ist eine Heuristik und bei großen Zeitskalenunterschieden über `progress_window` anpassbar. `max_samples` begrenzt ein unbeabsichtigt extrem dichtes Ausgaberaster. Die Vorgaben sind Annahmen.
- Fehlversuche werden vom letzten bestätigten Zustand getrennt. Digitale Ereignisse verbleiben bis zur Bestätigung im Puffer. Beim regulären Abbruch zwischen Rasterpunkten wird der letzte analoge Zustand zusätzlich geschrieben. Die Zuordnung von Fehlermeldungen zu Netz- und Bauteilnamen beruht teilweise auf der Meldung selbst.
## Prüfung des Gesamtprojekts

- 49 Rust-Tests einschließlich der zwei KiCad-Exporte. Hinzu kommen sechs Schemas, acht Aufträge, Negativtests und 18 vollständig durchgelaufene Messreihen. Die native Oberfläche wurde unter Windows mit einem automatisierten Start- und Schließtest und zusätzlich mit egui-Tests ohne Fenster geprüft. Ein manueller Bedienungstest aller Dialoge steht aus.
- Die Messungen führten zur Anpassung der Standardwerte auf `rtol = 4e-5` und `max_delta = 512`. Vorher überschritt die RC-Ladung die 5-mV-Grenze und die 256-stufige Gatterkette erreichte das Rundenlimit. Details im [Vergleichsbericht](VERGLEICH.md).
- Der Compiler ordnet die Netze nach Modellart zu und protokolliert die Zuordnung. Eine direkte Verbindung zwischen idealem Logiknetz und elektrischen Bauteilen ohne Pinprofil wird abgewiesen. Die Auswahl der Familie erfolgt über das Bauteilmodell. Eine automatische Optimierung ganzer Netze nach Pegelverträglichkeit steht aus.
- Die Beispielkennlinien sind keine kalibrierten Herstellerdaten. Der Vergleich mit ngspice 46 und XSPICE zeigt die Wirkung verschiedener Ausgangsstufen. Er beantwortet die Stabilitätsfrage für die ursprünglichen Schaltungen noch nicht.
## Sprachwahl der Desktop-Oberfläche

- Die Auswahl wird in einer eigenen Datei gespeichert. Windows verwendet `%APPDATA%\YetAnotherCircuitSim\language`, Linux `$XDG_CONFIG_HOME/YetAnotherCircuitSim/language` oder standardmäßig `~/.config/YetAnotherCircuitSim/language`. Kann die Datei nicht geschrieben werden, bleibt der Wechsel für die Sitzung aktiv.
- Die Oberfläche übersetzt die Bedienelemente, Statusangaben und Diagnoseüberschriften. Technische Details aus dem Rechenkern und externe Fehlermeldungen bleiben in der Originalsprache. Systemdialoge verwenden die Sprache des Betriebssystems.
- Die Tests prüfen die Erkennung regionaler Sprachvarianten, englische Ersatztexte, gespeicherte Einstellungen, Platzhalter und einen Wechsel per Klick bei geöffnetem Simulationsauftrag. Für weitere Sprachen eine TOML-Datei in `gui/locales` anlegen und die Sprache in `gui/src/i18n.rs` registrieren. Danach die GUI neu bauen.

## G4 – Interaktive KiCad-Schaltplanansicht

- Der Rust-Renderer in `gui/src/schematic/` liest eingebettete Symbolgeometrie, Felder, Pins, Leitungen, Verbindungspunkte und hierarchische Blätter. Die KiCad-Netzliste liefert die elektrischen Zuordnungen. Bei unklarer Zuordnung bietet die Ansicht keine automatische Messung an. Freie Grafiken und Textformatierungen sind vereinfacht. Eingebettete Bilder und vollständige Busauflösung sind offen.
- Das Hauptblatt und die geladenen Unterblätter werden während der Sitzung auf Änderungen geprüft. Eine Aktualisierung prüft den gespeicherten Auftrag und die Auswahl für den nächsten Lauf vor dem Ersetzen. Änderungen der Geometrie werden nach Bestätigung neu eingelesen. Die ursprünglichen KiCad-Dateien bleiben unverändert.
- Abnahme unter Windows mit KiCad 10.0.3 am Spannungsteiler und am mehrseitigen Beispiel. Der manuelle Test mit R1 zeigte bei 5 V Eingang 2,5 V am Ausgang und 2,5 mA durch den Widerstand. Die Tests prüfen unter anderem Pin- und Netzauswahl, Blattinstanzen, Messrichtung, Differenzkurven, fehlende Werte und Kreuzungen.
- Die optionale Verbindung verwendet [KiCad-Python](https://docs.kicad.org/kicad-python/schematic.html) zum Ermitteln des gespeicherten Hauptblatts. Die Pfadauflösung und das Abweisen ungespeicherter Änderungen wurden mit einem Testobjekt geprüft. Ein laufender KiCad-11-Editor stand für die Abnahme nicht zur Verfügung.

## Refactoring R1 bis R7

- Die Tests für die Oberfläche liegen nach Arbeitsbereich, Diagrammen und Simulation getrennt unter `gui/src/ui_tests/`. Die Darstellung unter `gui/src/view/` trennt analoge und digitale Kurven, Cursor, Navigation, Diagnose und Kanalauswahl.
- `SimulationError` beschreibt Laufzeitfehler. Die Schrittsteuerung prüft die Fehlervariante. Die Texte und Fehlercodes für Protokoll und Diagnosedatei entstehen bei der Ausgabe.
- `Measurements` bündelt den Messkanalkatalog mit Aufzeichnungsfilter, sichtbaren Signalen, Busdefinitionen, Spannungsdifferenzen und Diagrammgruppen. Die Ergebnisdaten halten Messreihen und die für die Darstellung benötigten Sichtbarkeitsmerkmale. Eine Änderung der Anzeige lässt die Aufzeichnung unverändert.
- `Worker` kapselt den Hintergrundthread und unterscheidet eine angeforderte von einer bestätigten Pause. `Run` verwaltet den Auftrag und verhindert das Ersetzen eines aktiven Laufs.
- `config::Analysis` und `SolverSettings` beschreiben die Analyse im Dateiformat. `Simulation::prepare` ermittelt die numerischen Grenzen in SI-Einheiten und löst die Messkanäle auf. Analoge Messungen verwenden vorberechnete Indizes und Stromrichtungen. Digitale Aliase teilen sich ein Netz und speichern den zuletzt ausgegebenen Wert pro Signal.
- Bei direkter Verwendung von `Digital::run`, `Digital::settle` oder `transient::simulate` wird eine nachträglich geänderte Liste digitaler Ausgabekanäle vor der Auswertung neu aufgelöst.

### Laufzeitvergleich der Messkanäle

`python tools/benchmark_probes.py VORHER_EXE NACHHER_EXE` vergleicht zwei Release-Versionen an einer Widerstandskette mit 48 Widerständen und 146 Messkanälen. Das Skript wechselt die Reihenfolge der beiden Programme ab. Es prüft die analogen CSV-Dateien byteweise und vergleicht die Statistik ohne das Feld `runtime_s`. Nach einem Aufwärmlauf je Version gibt es den Median von sieben gemessenen Simulationszeiten aus. Die Werte hängen von Schaltung, Rechner und Auslastung ab.

## Refactoring R8 bis R15

- **R8** – Die Oberfläche bereitet einen Auftrag einmalig mit `Simulation::prepare_owned` vor. Der Hintergrundthread übernimmt die vorbereitete Simulation. Die Kommandozeile kann weiterhin einen geliehenen Auftrag verwenden.
- **R9** – Die Schrittdiagnose speichert Zielzeiten und Iterationszahlen blockweise, Ablehnungsgründe nur bei Bedarf. Startzeiten ergeben sich aus dem letzten akzeptierten Schritt. Die vollständige Historie bleibt verfügbar. Ihr Speicherbedarf wächst weiterhin mit der Zahl der Versuche.
- **R10** – `gui/src/data/reader.rs` liest vollständige Zeilen bis zum veröffentlichten Zeitpunkt ein. Digitale Ereignisse finden ihren Kanal über einen Index. Beim Nachladen müssen die Kanalbeschreibungen unverändert bleiben.
- **R11** – `Project` verwaltet Projektdateien, bearbeitete Einstellungen und Importe. `Run` koordiniert den Simulationslauf.
- **R12** – `Integrator` trennt Arbeitspunkt, Schrittversuch, Wiederholung, Annahme und Fortschrittsprüfung. `State` hält den akzeptierten Zustand und die Schrittweite.
- **R13** – Ausdrücke, Tabellen und Zähler liegen in eigenen Modulen unter `src/logic/`. Wahrheits- und Zustandstabellen teilen die Regeln für Flanken, unbekannte Werte und gleichzeitige Treffer.
- **R14** – `Quantity` kennzeichnet Spannung, Strom und Logik. Der Solver legt die Größe beim Anlegen der Unbekannten fest. Die Oberfläche liest bei analogen Ergebnisspalten die Einheiten V und A aus den Metadaten.
- **R15** – `FailureDetail` hält Meldung, Fehlerort und Zeitpunkt getrennt. Die Ausgabe ordnet die betroffenen Bauteile, Netze und Pins anhand der Schaltung zu. Einzelheiten stehen im [Ausgabeformat](OUTPUT_FORMAT.md#4-diagnosen).

## Refactoring R16 bis R23

- **R16** – Das Öffnen eines Ergebnisverzeichnisses übernimmt die Ansicht erst nach erfolgreichem Lesen. Bei einem Fehler im laufenden CSV-Import werden neu angehängte Zeilen und die Lesepositionen beider Dateien zurückgesetzt. Erst anschließend dürfen sich abgeleitete Kurven und Busse ändern.
- **R17** – KiCad- und SPICE-Importe entstehen in einem temporären Verzeichnis und durchlaufen die Prüfung des Simulators. Die Veröffentlichung legt die Simulationsdatei zuletzt an. Bei einem gemeldeten Schreibfehler versucht die Anwendung, bereits veröffentlichte Dateien wieder zu entfernen oder die vorherige Fassung wiederherzustellen. Ein Prozessabsturz während des Austauschs mehrerer Dateien bleibt ein möglicher Sonderfall.
- **R18** – `Measurements` verwaltet Busdefinitionen, Differenzkurven und sichtbare Signale. `SignalList` erhält die Reihenfolge der analogen und digitalen Signale. Der Aufzeichnungsdialog bearbeitet eine unabhängige Liste. Das Dateiformat bleibt unverändert.
- **R19** – Die Schaltplanansicht trennt Werkzeugleiste, Mausgesten und Messaktionen. Erst eine vollständige Spannungsdifferenz löst die Anzeige der neuen Kurve aus.
- **R20** – Menü, Tastenkürzel und Werkzeugleiste verwenden dieselben Verfügbarkeitsregeln. Projektimport, Dateizuordnung und Simulationsstart haben eigene Funktionen.
- **R21** – Die digitale Simulation löst pro Delta-Zyklus zuerst alle Treiber auf. Anschließend werden geänderte Gatter ausgewertet, Verzögerungen angewendet und Änderungen ausgegeben. Ein bereits geplanter Übergang behält bei unverändertem Ziel seinen Zeitpunkt.
- **R22** – `Unknowns` und `Branches` indizieren die analogen Unbekannten und Bauteilzweige. Die Reihenfolge der Matrixspalten und der Stromsummen bleibt erhalten. Rust-Aufrufer können `Analog::names` und `Analog::parts` weiterhin als Slices lesen. Direkte Änderungen an den früheren Vektoren sind durch die neuen Typen eingeschränkt.
- **R23** – Die Busdefinition und die Erkennung zusammenhängender Bitfolgen liegen in `gui/src/bus.rs`. Darunter trennen `stream.rs`, `editor.rs` und `panel.rs` die inkrementelle Berechnung, den Dialog und die Seitenleiste.

## Refactoring R24 bis R29

- **R24** – Der Ergebnisleser prüft die CSV-Kopfzeilen, die zeitliche Reihenfolge und die Breite und Zeichen digitaler Werte. Innerhalb eines Zeitpunkts gilt für digitale Änderungen die Reihenfolge nach Delta-Zyklus und Kanal. Die Live-Ansicht übernimmt nur vollständige Zeilen bis zum veröffentlichten Zeitpunkt.
- **R25** – `InputIssue` und `SourceLine` geben Fehlerart und Quellzeile an die Oberfläche weiter. Der ausführliche Fehlertext bleibt für die Diagnose erhalten.
- **R26** – Das Dokument des Modelleditors verwaltet Entwurf, Validierung, Rückgängig-Funktion und Speichern. Das Textfeld kann unveränderten Quelltext direkt aus dem Dokument lesen.
- **R27** – Der Vergleich mit einem früheren Lauf indiziert Kurven und digitale Kanäle nach Namen. Änderungen an Anzeigebussen aktualisieren den digitalen Index.
- **R28** – Der KiCad-Import gruppiert Anschlüsse nach Bauteil und prüft die Pinbelegung bei der Modellzuordnung. Beim LTspice-Import sind Anweisungen, Modellzuordnung und das Anlegen der Bauteile getrennt.
- **R29** – Unter `src/output/` liegen CSV-Ausgabe, Komprimierung, Statistik, Diagnosen und Statusverwaltung in eigenen Modulen. `Output` koordiniert die Reihenfolge. Erst nach dem Schreiben beider CSV-Datenströme wird der Fortschritt in `metadata.json` veröffentlicht.

## Refactoring R30 bis R35

- **R30** – Die Diagrammansicht reserviert für jede Zeile Platz und berücksichtigt sie beim Scrollen und Verschieben. Nur Zeilen im sichtbaren Bereich bereiten Kurven, Achsen und Cursorwerte zum Zeichnen auf.
- **R31** – Kanalsuche und Schaltplanimport lesen denselben geladenen Simulationsauftrag. Die Projektverwaltung übernimmt anschließend die Einstellungen und behält eine Kopie für den Vergleich mit der gespeicherten Fassung. Das Verschieben einer Kurve meldet Änderungen direkt an die Oberfläche.
- **R32** – `CompiledCircuit` bereitet den digitalen und den elektrischen Teil für Kanalsuche und Simulation vor. Für elektrische Gatter übernimmt das analoge Modell die Pinreihenfolge aus der bereits kompilierten Logikfunktion. Die eigenständige analoge Kompilierung bleibt möglich.
- **R33** – Treiber, Gattereingänge und digitale Messkanäle adressieren Netze über Indizes. Zwei wiederverwendbare Puffer trennen den bisherigen Zustand vom nächsten Delta-Zyklus. Die öffentlich zugängliche Zuordnung von Netznamen zu Werten übernimmt nur Änderungen. Die Reihenfolge der Treiber und der aufgezeichneten Kanäle bleibt erhalten.
- **R34** – Die KiCad-Ansicht trennt Beschriftung, Anschlusszuordnung, Leitungsgruppen und Bildausschnitt. Eine Kreuzung ohne gemeinsamen Endpunkt oder Verbindungspunkt verbindet zwei Leitungen nicht. Bei widersprüchlichen Netzzuordnungen bleibt eine Leitungsgruppe ohne Messpunkt.
- **R35** – `src/analog/assembly.rs` baut die Matrix auf. `src/analog/newton.rs` verwendet die Matrix der Residuenprüfung für die nächste Korrektur desselben Zustands. Verworfene Kandidaten werden nicht weiterverwendet. Ohne Dämpfungsschritte benötigt der Solver eine Anfangsmatrix und eine weitere pro Newton-Iteration.
