# Modellformat für YetAnotherCircuitSim

**Version 1 · Spezifikation für die Implementierung**

[Schaltung und Einheiten](INPUT_FORMAT.md) · [Modellschema](schemas/model.schema.json) · [Numerik und Beispiele](KONZEPT.md) · [Ausgabe](OUTPUT_FORMAT.md)

Modellbibliotheken verwenden `.yacs_lib` für JSON und `.yacs_lib_toml` für TOML. Eine Bibliothek enthält `schema_version = 1` und mindestens eine der folgenden benannten Sammlungen. JSON und TOML werden vor der Prüfung in dieselbe Datenstruktur übersetzt. Ein TOML-Datum oder ein nicht endlicher Zahlenwert ist kein gültiger Modellparameter.

| Sammlung | Inhalt und Referenzen |
|---|---|
| `models` | Instanziierbare Bauteile. Eine Schaltung verwendet ihren Namen in `model`. |
| `functions` | Digitale Funktionen ohne Gehäuse oder elektrische Eigenschaften |
| `families` | Versorgungs-, Eingangs- und Ausgangsmodelle, z. B. ein CMOS-Profil für 5 V |
| `packages` | Nummerierte Pins, Versorgungsanschlüsse und Zuordnung der Gatter |
| `timing` | Benannte Verzögerungen und Zeitbedingungen mit Quelle und Messbedingungen |

Alle in `libraries` aufgeführten Dateien bilden einen gemeinsamen Namensraum je Sammlung. Namen dürfen in verschiedenen Sammlungen gleich sein. Innerhalb einer Sammlung wird jede Doppeldefinition abgewiesen. Zuerst werden alle Definitionen registriert, dann werden die Referenzen aufgelöst. Die Reihenfolge darf das Ergebnis nicht beeinflussen.

## 1. Analoge Bauteile

Lineare Widerstände und Kondensatoren sind direkt in der [Schaltung](INPUT_FORMAT.md) definiert. Als erstes nichtlineares Bibliotheksmodell dient die [Diode D_demo](examples/models/analog.yacs_lib).

Für `kind = diode` sind `pins = ["A","K"]`, `source` und `current` Pflicht. Die unabhängige Spannung ist `V(A) − V(K)`. Die Kennlinie liefert den von A nach K fließenden Leitungsstrom. Das optionale Feld `charge` ergänzt die Ladung an A, an K wird ihr Gegenwert verbucht. Ohne `charge` ist der dynamische Anteil null.

| Feld einer Kennlinie | Bedeutung |
|---|---|
| `units` | Zwei Achseneinheiten. Spannung und Strom für `current` und Treiber, Spannung und Ladung für eine Ladungstabelle |
| `points` | Mindestens zwei endliche Zahlenpaare, Spannung streng steigend nach SI-Umrechnung |
| `interpolation` | `pchip` für formtreue kubische Hermite-Interpolation oder `linear` als stückweise lineare Referenz |
| `extrapolation` | `lower` und `upper` jeweils `tangent`. Fortsetzung mit Wert und Steigung am Rand |
| `constraints` | Optionale zusätzliche Prüfungen `nondecreasing` und `passive` |

Für `charge` ist alternativ `{"kind":"linear","capacitance":"4 pF"}` zulässig. Die Steigung einer Ladungstabelle ist die differentielle Kapazität. Wer über Kapazitätsmesswerte verfügt, integriert diese vor dem Import nach Abschnitt 3.2 des Konzepts. Ein konstanter Ladungsoffset beeinflusst die Strombilanz nicht.

**Physikalische Prüfung.** Gewöhnliche Dioden erfordern eine monotone, passive Stromkennlinie und eine nicht fallende Ladungskennlinie. Bei einem passiven Zweipol gilt $uI(u)\geq0$. Die Prüfung umfasst das Innere der Intervalle. Ein aktiver TTL-Eingang darf im LOW-Zustand Strom abgeben. Seine Kennlinie unterliegt keiner pauschalen Passivitätsforderung. Bereichsüberschreitungen werden im Ergebnisbericht zusammengefasst.

Für PCHIP werden die Knotenableitungen aus benachbarten Sekanten nach dem in Abschnitt 7 des Konzepts verlinkten Referenzverfahren berechnet. Bei zwei Stützstellen ist das Ergebnis linear. Für lineare Interpolation wird genau an inneren Stützstellen die rechte Steigung verwendet, am letzten Punkt die linke. Für Newton stammen Strom und Ableitung immer aus demselben Abschnitt.

## 2. Digitale Funktion und Instanz

Das [vollständige TOML-Beispiel](examples/models/digital.yacs_lib_toml) enthält eine NAND-Funktion, ihre alternative Wahrheitstabelle, einen Tristate-Treiber und das rein digitale Bauteil `NAND_ideal`. Für die Simulation zählt nur die im Modell referenzierte Funktion.

~~~toml
schema_version = 1

[functions.NAND2]
kind = "expression"
inputs = ["A", "B"]
outputs = ["Y"]
assign = { Y = "!(A & B)" }

[models.NAND_ideal]
kind = "digital"
function = "NAND2"
pins = ["A", "B", "Y"]
delay = {low_to_high = "1 ns", high_to_low = "1 ns"}
~~~

`pins` muss die Schnittstelle der Funktion vollständig abbilden. Bei einem rein digitalen Anschluss gibt es keinen messbaren analogen Strom. Ein Modell der Art `gate` ergänzt ein elektrisches Familienprofil und die Anschlüsse `VCC` und `GND`. `logic` enthält entweder `function` oder die Kurzform aus `op`, `inputs` und `output`. Die Kurzform kennt `nand`, `and`, `or`, `nor`, `xor` und `not`. Nur `not` erwartet genau einen Eingang, alle übrigen mindestens zwei.

### Funktionsarten

| `kind` | Semantik |
|---|---|
| `expression` | Je Ausgang ein Ausdruck in `assign`. Keine Schleifen oder Nebenwirkungen. |
| `truth_table` | `rows` im Format `Eingänge \| Ausgänge`. Leerzeichen trennen Spalten. `-` ist ein beliebiger Eingang. Jede binäre Belegung muss eindeutig abgedeckt sein. |
| `state_table` | Zusätzlich `initial`, `default = hold` und optional `simultaneous_release`. `R` und `F` stehen für steigende und fallende Flanken. |
| `counter` | `bits`, `modulus`, `direction`, `clock`, `edge`, `reset`, `enable` und `output`. Optional synchrones `load` und kombinatorischer `carry`. Priorität Reset, Laden, Zählen, Halten. |
| `composite` | Benannte Blöcke in `blocks` und Ausgangszuordnung in `connections`. Blocktypen sind `shift_register`, `register` und `tristate`. Die Beispiele im [Konzept](KONZEPT.md) zeigen die Portbelegung. |

Die Ausdruckssprache umfasst Bezeichner, qualifizierte Blockausgänge wie `shift.Q`, vorzeichenlose Dezimalzahlen, Bit- und Bereichsauswahl sowie Klammern. Bindung von stark nach schwach gilt für Auswahl per eckiger Klammer, `!`, `+ -`, `<< >>`, `==`, `&`, `^`, `|` und `? :`. Binäre Operatoren sind linksassoziativ, die bedingte Auswahl rechtsassoziativ. Namen in Ausdrücken dürfen keinen Bindestrich enthalten. Die Breite eines Zahlenliterals folgt dem Kontext, Überbreite erzeugt eine Diagnose. Zähler benötigen einen Modulus von mindestens 2 und höchstens $2^{bits}$.

### Zustand, Konflikte und Zeit

- Ein Eingang hat den Wert `0`, `1`, `X` oder `Z`. `Z` bedeutet ausgeschalteter Treiber. Ein ungetriebenes Netz ergibt `Z` und wird beim Lesen ohne Ruhepegel als unbekannt behandelt. Gegensätzliche aktive Treiber ergeben `X` und eine Diagnose.
- Passen bei unbekannten Eingängen mehrere binäre Fälle, bleibt je Bit nur ein übereinstimmendes Ergebnis bekannt. Bei unsicherer Flanke sind sowohl Auslösen als auch Halten zu berücksichtigen. `simultaneous_release` überschreibt für die gemeinsame Freigabe der genannten aktiven LOW-Eingänge das normale Ergebnis.
- Alle getakteten Blöcke einer Ereignisrunde lesen denselben vorherigen Zustand. Die nächste Runde verarbeitet Auswirkungen ohne Zeitverzug. Rücknahmen analoger Versuchsschritte verwerfen auch vorgemerkte Ereignisse.
- `delay.low_to_high` und `delay.high_to_low` sind nicht negative interne Laufzeiten. Ein vor Ablauf zurückgenommener Umschaltauftrag wird aufgehoben. Für Übergänge nach `X` oder ohne speziellere Zeitangabe nach `Z` gilt die größere der beiden Zeiten. Die elektrische Flanke setzt erst nach der Laufzeit ein.

## 3. Elektrische Profile und Gehäuse

Das [CMOS-Beispiel](examples/models/logic.yacs_lib) benutzt eine Schaltschwelle von 2,5 V bei 5 V Versorgung. Die Zahlen sind Modellannahmen. Ein realer Datensatz nennt in `source` Hersteller, Revision und Fundstelle oder kennzeichnet eine Schätzung.

| Teil des Profils | Festlegung |
|---|---|
| `supply` | Nennspannung zwischen VCC und GND. Das erste Profil setzt eine feste Versorgung voraus. Abweichende Nennspannungen werden abgelehnt. |
| `input` | `capacitance` gegen GND und optional `current` als vorzeichenrichtige Eingangskennlinie. `threshold` ist eine Spannung oder ein Objekt mit `rising` und `falling` für echte Hysterese. |
| `output` | `kind` ist `push_pull`, `tristate`, `open_collector` oder `open_drain`. Die letzten beiden haben nur `pull_down`. `rise` und `fall` sind positive Flankenzeiten. |
| Treiber | `pull_up` verwendet VCC minus Pinspannung, `pull_down` Pinspannung minus GND. Aktivierungsgewichte verlaufen nach `smoothstep` gemäß Abschnitt 3.4 des Konzepts. Der logische Zustand steuert den Treiber, der analoge Solver bestimmt die Pinspannung. |

Bei einer einfachen Schwelle gilt HIGH ab Erreichen der Schwelle, sonst LOW. Bei Hysterese gilt `falling < rising`. Dazwischen bleibt der letzte bekannte Wert erhalten, bei unbekanntem Anfangszustand `X`. Für Open Collector und Open Drain bedeutet eine logische Eins Freigabe. Bei einem unbekannten elektrischen Treiberzustand muss der Solver die Mehrdeutigkeit melden. Ohne spezifiziertes Ersatzmodell bricht er den betroffenen Lauf ab, anstatt eine beliebige Ausgangsspannung einzusetzen.

Für `kind = device` referenziert `package` das Gehäuse, `family` die Elektrik und `timing` die Zeitdaten. Die Ganzzahl `pins` im Gehäuse zählt die Anschlüsse ab 1. `power` nennt VCC und GND. Jede Zeile von `units` belegt die in `pin_order` genannten Funktionsanschlüsse. Die Nummern müssen eindeutig, vollständig und im gültigen Bereich liegen. In der Schaltung sind die Schlüssel dann Zeichenketten wie `"14"`.

Der benannte Zeitdatensatz enthält `source`, `conditions` und `delay`. Optional sind `setup`, `hold`, `min_pulse`, `enable` und `disable` als Zeitgrößen zulässig. Zeiten gelten in Version 1 für den gesamten Baustein. Eine spätere Unterscheidung nach Pfad oder Pin erfordert eine Schemaerweiterung.

## 4. Umfang der Version 1

Die Dateien definieren die ersten direkt nutzbaren Modellarten und die digitalen Blöcke. Der Compiler meldet fehlende Fähigkeiten als `UNSUPPORTED_FEATURE`. Die [aktiven Beispiele](examples/models/active.yacs_lib) ergänzen `npn` mit gemeinsamer Übergangskennlinie `junction` und den beiden Transportfaktoren `alpha_f` und `alpha_r` zwischen 0 und 1. Das optionale Feld `base_emitter_capacitance` enthält eine positive Kapazität in Farad mit optionalem SI-Präfix. Ihr Ladestrom geht mit entgegengesetzten Vorzeichen in Basis- und Emitterstrom ein. Ohne dieses Feld bleibt das Modell statisch. `comparator` und `opamp` verwenden `gain`, `resistance`, `current_limit` und optional die Zeitkonstante `tau`. Der Differenzeingang P minus N steuert eine glatte, strombegrenzte Ausgangsstufe. Der [Zähler](examples/counter/circuit.yacs_ckt) belegt seine Ausgangsbits einzeln mit Q0 bis Q3. Bei eigenständigen analogen Teilschaltungen und mehrdimensionalen Kennfeldern stehen bisher die Modellansätze im Konzept. Vor ihrer Implementierung sind eigene Schemaeinträge und Referenzfälle erforderlich. Freie, ungeprüfte Parameterobjekte sind nicht vorgesehen.

### Analoge Makromodelle

In `examples/models/active.yacs_lib` verwendet `nmos` die Anschlüsse D, G, S, die Schwellspannung `threshold`, den positiven Zahlenwert `beta` in A/V² und die passive Diodenkennlinie `body` von S nach D. Das Kanalmodell verwendet das quadratische Langkanalgesetz ohne Gate-Kapazitäten. `opamp` verwendet wie `comparator` die Anschlüsse P, N, Y, VCC, GND sowie Verstärkung, Ausgangswiderstand und Stromgrenze. Das optionale `tau` in Sekunden ergänzt einen dominanten Pol. Die Beispielparameter sind frei gewählt.

### Register und Zeitfenster

`examples/models/shift.yacs_lib_toml` zeigt die Funktionsblöcke des 74HC595 mit gemeinsamem Register-Snapshot je Ereignisrunde. Interne Quellen sind Ports oder Registerausgänge mit absteigenden Bereichen bzw. Einzelbits. `check` verknüpft bei einem digitalen Modell die Felder `data`, `clock`, `edge` mit einem benannten `timing`-Profil. Verstöße gegen Setup, Hold und minimale Taktpulsdauer erzeugen Warnungen. Die Logik arbeitet deterministisch weiter. `enable` und `disable` überschreiben die Standardverzögerung bei Wechseln aus und nach Z.
