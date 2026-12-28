# Eingabeformat für YetAnotherCircuitSim

**Version 1 · Spezifikation für die Implementierung**

[Konzept](KONZEPT.md) · [Modellbibliotheken](MODEL_FORMAT.md) · [Ergebnisse](OUTPUT_FORMAT.md)

Ein Auftrag in `simulation.json` wählt eine Schaltung in `circuit.json` aus. Dieselbe Schaltung kann mit mehreren Aufträgen untersucht werden. Dateinamen sind frei wählbar. Alle relativen Verweise beziehen sich auf die Datei, in der sie stehen. Jede Schaltung bestimmt ihre eigenen Bibliotheken.

| Datei | Strukturprüfung | Vollständiges Beispiel |
|---|---|---|
| Schaltung | [circuit.schema.json](schemas/circuit.schema.json) | [RC-Glied](examples/rc/circuit.json) |
| Auftrag | [simulation.schema.json](schemas/simulation.schema.json) | [RC-Ladung](examples/rc/simulation.json) |
| Bibliothek | [model.schema.json](schemas/model.schema.json) | [Diode](examples/models/analog.json) |

Alle Schemas verwenden JSON Schema Draft 2020-12. Sie legen Feldnamen, Typen und zulässige Kombinationen fest. Die folgenden fachlichen Prüfungen ergänzen die Schemas. Die Dateien spezifizieren die Schnittstelle des Rust-Programms. Der Prüfer am Ende dieses Dokuments kann bereits separat ausgeführt werden.

## 1. Gemeinsame Regeln

- UTF-8, JSON ohne Kommentare, keine doppelten Schlüssel und keine unbekannten Felder. Für Bibliotheken ist auch TOML erlaubt. Jede Wurzel enthält `schema_version` als Ganzzahl 1. Unbekannte Versionen werden vor der Kompilierung abgewiesen.
- Bezeichner bestehen aus ASCII-Buchstaben, Ziffern, Unterstrichen und Bindestrichen. Das erste Zeichen darf kein Bindestrich sein. Groß- und Kleinschreibung unterscheiden Namen. Der Punkt trennt Instanz und Anschluss. `Q[3:0]` bezeichnet einen Bus, `Q[0]` sein niederwertigstes Bit.
- Größen sind Zeichenketten mit Dezimalpunkt, optionalem Exponenten, **einem Leerzeichen** und Einheit. Beispiele sind `"4.7 kOhm"`, `"1e-3 s"` und `"-2 mA"`. Zulässige Basiseinheiten sind `V`, `A`, `Ohm`, `F`, `C` und `s`. Präfixe sind `f p n u µ m k M G` oder leer. `u` und `µ` bedeuten beide Mikro. Punktpaare in Tabellen verwenden die expliziten Achseneinheiten.
- Umrechnung nach SI in endliche `f64`-Werte. Dimensionsfehler, Überlauf und positive Größen, die auf null unterlaufen, sind Fehler. Zeitangaben sind nicht negativ. Widerstände, Bauteilkapazitäten, Schrittweiten und Perioden müssen positiv sein.
- Ladefolge für den Importer ist Syntax, Schema, Auflösung der Verweise, Einheiten, fachliche Prüfungen und Topologie. Jede Meldung nennt Quelldatei und Objektpfad. Die Reihenfolge der Bibliotheken ändert keine Definition.

## 2. Schaltung

`ground` benennt das Bezugspotential, üblicherweise `"0"`. In rein digitalen Schaltungen darf es unbenutzt bleiben. `libraries` ist eine optionale Liste eindeutiger Dateipfade, standardmäßig leer. `components` enthält mindestens eine Instanz. Gleiche Netznamen verbinden Pins. IDs sind innerhalb einer Schaltung eindeutig.

Jede Instanz besitzt `id`, `pins` und genau eine Auswahl über `kind` oder `model`. Die Schlüssel von `pins` sind die Anschlüsse des Bauteils, die Werte die Netznamen. Bei Zweipolen ist die Spannung `V(p) − V(n)`. Positiver Strom tritt bei `p` ein und bei `n` aus.

| Auswahl | Pins | Weitere Angaben |
|---|---|---|
| `kind = resistor` | `p, n` | `value` in Ohm |
| `kind = capacitor` | `p, n` | `value` in Farad, optional `initial_voltage` in Volt |
| `kind = voltage_source` | `p, n` | `waveform` in Volt |
| `kind = current_source` | `p, n` | `waveform` in Ampere, positiv von p nach n |
| `kind = logic_source` | `y` | `events` als geordnete Paare aus Zeit und einer Bitfolge aus `0 1 X Z` mit der Breite des Netzes, höchstens 64 Bit |
| `model` | laut Bibliothek | Referenz auf einen Eintrag in `models`. Alle Pins genau einmal mit passender Breite verbinden |

Eine digitale Quelle benötigt einen Eintrag bei null. Alle weiteren Zeiten steigen streng. Bis zum nächsten Ereignis bleibt der alte Wert gültig. Ein elektrisches Netz benötigt einen modellierten Treiber. Eine ideale Logikquelle legt keine analoge Ausgangsspannung fest.

### Quellenverläufe

| `waveform.kind` | Felder und Bedeutung |
|---|---|
| `dc` | `value` ist über die gesamte Zeit konstant. |
| `pwl` | `units` enthält Zeit- und Signaleinheit. `points` enthält mindestens zwei Paare ab Zeit null mit streng steigenden Zeiten. Zwischen Punkten wird linear interpoliert, danach der letzte Wert gehalten. |
| `pulse` | `low`, `high`, `delay`, `rise`, `width`, `fall`, `period`. Nach der Wartezeit folgen linearer Anstieg, HIGH-Plateau, linearer Abfall und LOW bis zum nächsten Periodenbeginn. |

Bei Pulsen müssen Flankenzeiten und Plateau positiv sein. Ihre Summe darf die Periode nicht überschreiten. Quellenknicke begrenzen den Integrationsschritt. Zeitlich zusammenfallende Änderungen werden gemeinsam verarbeitet.

## 3. Simulationsauftrag

Der folgende Auftrag gehört zum [Spannungsteiler](examples/divider/circuit.json). Der Ausgangsordner wird beim Aufruf gewählt.

~~~json
{
  "schema_version": 1,
  "circuit": "circuit.json",
  "analysis": {
    "kind": "transient",
    "initial": "operating_point",
    "method": "backward_euler",
    "stop": "2 ms",
    "max_step": "1 ms"
  },
  "output": {
    "format": "csv",
    "sampling": "uniform",
    "interval": "1 ms",
    "analog": ["V(out)", "I(R1.p)"],
    "digital": []
  }
}
~~~

Die Zeit startet bei null und endet einschließlich `stop`. `stop` und `max_step` sind positiv. `max_step` begrenzt die Integrationsschritte, unabhängig vom Ausgaberaster. Der letzte Schritt wird auf die Endzeit begrenzt. Reine Digitalschaltungen springen zwischen Ereignissen. Die analogen Einstellungen bleiben im Auftrag dokumentiert.

| `analysis` | Verhalten |
|---|---|
| `kind` | Version 1 definiert die Transientenanalyse `transient`. |
| `initial = operating_point` | Stationäre Gleichungen mit den Quellenwerten bei null lösen. Explizite Kondensatoranfangsspannungen sind hier unzulässig. |
| `initial = specified` | Jeder explizite Kondensator benötigt `initial_voltage`. Diese Spannungen bei null vorgeben und die übrigen Unbekannten konsistent lösen. Widersprüche sind Fehler. |
| `method` | `backward_euler` ab M1, `bdf2` als Ausbau in M6 mit Euler-Start. Nicht implementierte Optionen explizit mit `UNSUPPORTED_FEATURE` ablehnen. |
| `solver` | Optionales Objekt. Fehlende Felder übernehmen die unten angegebenen Startwerte. |

Digitale Speicher folgen ihrem Modell. Bei null werden Eingangswerte und aktive asynchrone Steuersignale ausgewertet. Kombinatorische Logik wird für den Startzustand ohne Laufzeiten stabilisiert. Dabei entsteht keine künstliche Taktflanke. Für die Kopplung gilt die Begrenzung der Ereignisrunden aus Abschnitt 4.5 des Konzepts.

### Vorgeschlagene gemeinsame Startwerte für den Solver

| Feld | Vorgabe | Bedeutung |
|---|---|---|
| `initial_step` | Minimum aus `max_step` und `stop / 100` | Erster analoger Versuch vor Berücksichtigung der Ereignisse |
| `min_step` | `1 fs` | Untergrenze für Wiederholungen nach numerischen Fehlern |
| `rtol` | `4e-5` | Relative Fehlertoleranz |
| `atol_v`, `atol_i` | `1 uV`, `1 nA` | Absolute Fehlergrenzen für Spannung und Strom |
| `max_newton` | 30 | Korrekturen pro nichtlinearer Lösung |
| `max_retries` | 12 | Weitere Versuche pro Zeitschritt |
| `max_delta` | 512 | Ereignisrunden am selben Zeitpunkt |
| `max_samples` | 10000000 | Maximale Zahl der Zeilen bei gleichmäßigem Ausgaberaster, vor dem Start geprüft |
| `progress_window` | 4096 | Nach dieser Zahl akzeptierter Schritte muss die Zeit um mindestens 10⁻¹⁰ der am Fensteranfang verbleibenden Dauer fortgeschritten sein. Null deaktiviert diese zusätzliche Prüfung. |
| `max_steps` | 1000000 | Obergrenze für akzeptierte und verworfene analoge Versuche zusammen |

Toleranzen müssen positiv sein. Für den nominellen Start gilt `min_step ≤ initial_step ≤ max_step`. Eine kürzere Reststrecke bis zu einer Ereignisgrenze oder zum Ende ist zulässig, sofern die Zeit darstellbar fortschreitet. Bei erneutem Fehler unterhalb der Grenze wird mit Diagnose abgebrochen. Die obigen Werte sind Entwurfsparameter, ihre Eignung wird in M1 bis M6 gemessen.

## 4. Signale und Aufruf

`output` ist Pflicht. Mindestens eine der beiden Listen `analog` und `digital` enthält ein Signal. Das optionale Feld `voltage_differences` auf oberster Ebene speichert geordnete Paare für die Anzeige, etwa `[["V(in)", "V(out)"]]`. Beide Spannungen müssen in `output.analog` vorkommen. Die GUI subtrahiert jeweils den zweiten Wert vom ersten. Die CSV-Datei enthält die beiden Ausgangsgrößen. Die [Ausgabespezifikation](OUTPUT_FORMAT.md) legt Messausdrücke, Filter, Abtastung und Ergebnisdateien fest. Fehlende Netze, Pins oder unpassende Signaltypen sind Eingabefehler.

Die CLI akzeptiert folgende Aufrufe.

~~~text
yacs check examples/rc/simulation.json
yacs run examples/rc/simulation.json --out results/rc
~~~

`check` prüft Bibliotheken, Pinzuordnung, Signaltypen, Messkanäle und Solverparameter. Ob das Gleichungssystem singulär ist, zeigt sich beim Lösen. `run` führt dieselben Prüfungen aus und schreibt in einen neuen oder leeren Ordner. Bestehende Ergebnisse werden nicht überschrieben. Rückgabewerte sind 0 für Erfolg, 2 für ungültige oder nicht unterstützte Eingaben, 3 für numerischen Abbruch, 4 für Ein-/Ausgabefehler und 130 für einen Benutzerabbruch.

## 5. Beispiele und Prüfung

| Beispiel | Testziel |
|---|---|
| [Spannungsteiler](examples/divider/simulation.json) | Zwei gleiche Widerstände an 5 V ergeben 2,5 V und 2,5 mA. |
| [RC-Ladung](examples/rc/simulation.json) | Bei anfangs 0 V nach 1 ms rund 3,1606 V. |
| [Diode mit RC-Glied](examples/diode-rc/simulation.json) | Rampenquelle, PCHIP, adaptive Ausgabe. Stationärer Grenzwert rund 589,90 mV. |
| [Digitales NAND](examples/digital/simulation.json) | TOML, zwei Ereignisfolgen und 1 ns Laufzeit. |
| [CMOS-Inverter mit Last](examples/mixed/simulation.json) | Pulsquelle, NAND mit B an HIGH, 20 pF Last und getrennte logische und elektrische Messung. |

Der [Beispielprüfer](tools/check_formats.py) benötigt Python ab 3.11 und das Paket `jsonschema` ab 4.22. Aufruf aus dem Projektordner mit `python tools/check_formats.py`. Er prüft die gelieferten Dateien und gezielte Fehlerfälle. Die vollständige fachliche Prüfung der Schaltung ist Aufgabe des künftigen Rust-Compilers.

## 6. KiCad 10 und 11

Das Programm importiert eine XML-Netzliste oder ruft für `.kicad_sch` die KiCad-CLI auf. Hierarchische Netznamen werden eindeutig maskiert. Masse heißt `GND` oder `0`. R, C, V und I verwenden Pin 1 für den positiven Anschluss und Pin 2 für den negativen Anschluss. Quellen beginnen als Gleichquellen. Für `74HC00` und `74LS00` gilt die 14-polige Belegung aus der Bibliothek.

| Feld am KiCad-Symbol | Beispiel | Bedeutung |
|---|---|---|
| `YACS_Model` | `NPN_demo` | Modell der mitgelieferten Bibliothek. Alternativ den Modellnamen als Bauteilwert angeben. |
| `YACS_Pins` | `E B C` | Namen der Modellanschlüsse in Reihenfolge der physischen Pins ab 1. Einzelne Leerzeichen trennen die Einträge. |

D und LED mit den üblichen Symbolnamen erhalten die Beispielmodelle `D_demo` bzw. `LED_demo` mit K an 1 und A an 2. Die Reihenfolge ist über `YACS_Pins` änderbar. Für `NPN_demo`, `NMOS_demo`, `CMP_demo` und `OP_demo` ist die Reihenfolge explizit anzugeben. Die Zuordnung nach Symbolnamen ersetzt keine Prüfung des Bauteils.

`kicad-base.json` enthält den letzten unveränderten Import. Bei `refresh` werden lokale Änderungen von Modell, Quellenverlauf, Anfangsspannung und Wert bei identischer Referenz übernommen, wenn der neue Schaltplan dem nicht widerspricht. Neue Verdrahtung kommt aus KiCad. Bei einem Konflikt bleibt die bisherige Schaltung erhalten. Der Analyseauftrag wird vor dem Ersetzen gegen die neue Schaltung geprüft.

Beim Schaltplanimport speichert `kicad-view.json` im Projektordner den absoluten Quellpfad, den Lesezeitpunkt, ursprüngliche Netznamen und die Zuordnung physischer Pins zu Modellanschlüssen. Die GUI liest daraus die Verknüpfung. Bei einem XML-Import bleibt die Messliste auch ohne Schaltplan nutzbar. Eine Aktualisierung aus XML löst die bisherige Schaltplanverknüpfung. Über „Schaltplan verknüpfen…“ lässt sie sich bei übereinstimmender Importbasis wiederherstellen.
