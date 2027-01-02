# Ausgabeformat für YetAnotherCircuitSim

**Version 1 · Spezifikation für die Implementierung**

[Simulationsauftrag](INPUT_FORMAT.md) · [Modellformat](MODEL_FORMAT.md) · [Konzept](KONZEPT.md)

Jeder Lauf erhält einen eigenen Ergebnisordner. Zeitreihen sind fortlaufend lesbare CSV-Dateien. Status, Statistik und Diagnosen sind JSON-Dokumente. Die [analogen](examples/divider/results/) und [digitalen Musterdateien](examples/digital/results/) sind von Hand erstellte Referenzdaten. Insbesondere ihre Laufzeiten und Schrittzähler sind keine Benchmarks.

## 1. Signale und Abtastung

Der Abschnitt `output` steht im [Simulationsauftrag](examples/mixed/simulation.yacs_sim). Seine Struktur prüft das [Auftragsschema](schemas/simulation.schema.json).

| Feld | Festlegung |
|---|---|
| `format` | `csv` für beide Signaldateien |
| `analog` | Geordnete Liste aus `V(net)` für Potential gegen Masse und `I(instance.pin)` für den gesamten in den Pin fließenden Strom einschließlich Ladungsanteil |
| `digital` | Geordnete Liste digitaler Netze, Busse oder logischer Pinwerte. `U1A.Y` bezeichnet den logischen Ausgang vor der elektrischen Treiberstufe. |
| `sampling` | `adaptive`, `uniform` oder `compressed`. Gilt nur für analoge Messwerte. |
| `statistics`, `diagnostics` | Optionale Schalter, beide standardmäßig `true`. `false` unterdrückt die jeweilige JSON-Datei. |

Beide Signallisten müssen vorhanden sein. Eine darf leer sein. Doppelte Einträge, unbekannte Namen und nicht messbare Größen sind Fehler. Ein rein digitales Netz hat keine definierte Spannung. Eine Spannungsmessung an einem elektrisch modellierbaren Netz erzwingt dessen analoge Behandlung. Das Beispiel [CMOS mit Last](examples/mixed/simulation.yacs_sim) zeichnet gleichzeitig `U1A.Y` und `V(out_n)` auf. So lässt sich die Verzögerung bis zum Erreichen des elektrischen Pegels ermitteln.

### Drei Arten der analogen Ausgabe

- **Adaptiv.** Anfangswert und jeder akzeptierte äußere Zeitschritt. Interne Newton-Versuche und verworfene Schritte tauchen nie auf. Die zwei Halbschritte der Euler-Fehlerschätzung zählen zusammen als ein äußerer Schritt.
- **Gleichmäßig.** `interval` ist eine positive Zeit. Die Zeitpunkte sind ganzzahlige Vielfache ab null. Der Endpunkt wird einmal ergänzt, wenn er außerhalb des Rasters liegt. Innerhalb eines glatten akzeptierten Intervalls wird in Version 1 linear interpoliert. Ein Raster kleiner als der Integrationsschritt erhöht die Ausgabeauflösung, aber nicht die Rechengenauigkeit.
- **Komprimiert.** `voltage_error` und `current_error` sind positive absolute Grenzen. Zwischen zwei gespeicherten Zeilen muss die lineare Rekonstruktion an jedem ausgelassenen akzeptierten Zeitpunkt für **alle** Kanäle innerhalb der jeweiligen Grenze liegen. Der Schreiber darf früher speichern, um den Puffer zu begrenzen. Anfang, Ende, Quellenknicke und beide Seiten von Sprüngen bleiben erhalten. Die Garantie bezieht sich auf die berechneten Stützstellen.

Bei Sprüngen wird bis zur linken Grenze und ab der rechten Grenze getrennt interpoliert. Auf einem exakten Rasterpunkt gilt der Wert nach Abschluss aller Ereignisrunden. Adaptiv und komprimiert sind am selben Zeitpunkt zwei Zeilen für einen Sprung zulässig, zuerst links, dann rechts. Bei einem regulären Abbruch wird der letzte gültige Zeitpunkt auch außerhalb eines gleichmäßigen Rasters ausgegeben. Die Digitalausgabe enthält immer die tatsächlichen Ereigniszeiten.

## 2. Ergebnisdateien

| Datei | Inhalt |
|---|---|
| [metadata.json](schemas/metadata.schema.json) | Version, Herkunft, Status, Zeitgrenze, Messkanäle und Einheiten |
| [analog.csv](examples/divider/results/analog.csv) | Gemeinsame Zeitachse und analoge Größen in SI-Einheiten |
| [digital.csv](examples/digital/results/digital.csv) | Anfangszustand und Änderungen der digitalen Signale |
| [statistics.json](schemas/statistics.schema.json) | Abschlussstatistik einschließlich verworfener Schritte |
| [diagnostics.json](schemas/diagnostics.schema.json) | Geordnete Liste maschinenlesbarer Meldungen |
| [simulation.log](examples/digital/results/simulation.log) | Laufende, menschenlesbare Meldungen einschließlich Abbruchgrund |

Textdateien verwenden UTF-8. CSV verwendet Komma als Trennzeichen, eine Kopfzeile, Dezimalpunkt, optionalen Exponenten und keine Tausendertrennzeichen. Der Schreiber verwendet LF, der Leser akzeptiert auch CRLF. Zahlen müssen endlich sein und bei erneuter Konvertierung nach `f64` ihren Wert behalten. Eine leere Signalliste erzeugt nur die Kopfzeile der betreffenden CSV-Datei.

### Analoge Messwerte

~~~csv
time_s,V(out),I(R1.p)
0,2.5,0.0025
0.001,2.5,0.0025
0.002,2.5,0.0025
~~~

Die Zeit in Sekunden fällt nie. Danach folgen die Messwerte in der Reihenfolge von `output.analog`. Die gleichnamigen Einträge in `metadata.analog` ordnen jeder Spalte `V` oder `A` zu. Alle Werte einer Zeile gehören zum gleichen Zeitpunkt.

### Digitale Ereignisse

~~~csv
time_s,delta,signal,value
0,0,a,0
0,0,b,1
0,0,y,1
5e-9,0,a,1
6e-9,0,y,0
1e-8,0,a,0
1.1e-8,0,y,1
~~~

Nach der Initialisierung erhält jedes Signal eine Zeile bei Zeit null und `delta = 0`. Danach wird nur eine Änderung des aufgelösten Werts gespeichert. `delta` ist die bei null beginnende Ereignisrunde am jeweiligen Zeitpunkt. Sortiert wird nach Zeit, Runde und Position in `output.digital`. Pro Signal und Runde ist höchstens eine Zeile zulässig. Fehlende Runden sind erlaubt, falls sie kein beobachtetes Signal verändern.

`value` ist Text aus `0`, `1`, `X` und `Z`. Ein Bus enthält genau `width` Zeichen einschließlich führender Nullen, höchstes Bit links. Bei gleichem Zeitpunkt und verschiedenen Runden bleibt die Reihenfolge erhalten. Zwischen Ereignissen gilt der zuletzt gespeicherte Wert.

## 3. Status, Statistik und Wiederherstellung

Vor der ersten Messung wird `metadata.json` mit `status = running` angelegt. `simulation` und `circuit` sind Pfade relativ zum Ergebnisordner. `stop_s` gibt die gewünschte Endzeit an. `last_time_s` ist zunächst `null` und wird beim Leeren der Schreibpuffer auf den letzten vollständig verarbeiteten Zeitpunkt aktualisiert. Der endgültige Status wird erst nach Abschluss aller aktivierten Ausgabedateien veröffentlicht.

| Status | Bedeutung |
|---|---|
| `running` | Noch aktiv oder unkontrolliert unterbrochen. Nur vollständig geschriebene Zeilen bis zum bestätigten Zeitpunkt verwenden. |
| `completed` | Die Endzeit wurde erreicht und alle Dateien wurden abgeschlossen. |
| `failed` | Solverfehler, ausgeschöpftes Budget oder Schreibfehler, soweit noch protokollierbar |
| `cancelled` | Geordneter Benutzerabbruch |

CSV und Log werden blockweise geschrieben. JSON-Zwischenstände werden zunächst in eine temporäre Datei im selben Ordner geschrieben und anschließend ersetzt. Bei einem harten Abbruch können aktuelle Puffer fehlen. Ein Leser darf einen unvollständigen letzten Datensatz nicht als Messwert behandeln. Eine ungültige Eingabe wird vor dem Start über den Fehlerkanal der CLI gemeldet.

**Statistik.** `simulated_time_s` entspricht dem letzten gültigen Zeitpunkt oder `null` ohne gültigen Zustand. `runtime_s` misst die verstrichene Laufzeit. `accepted_steps` und `rejected_steps` zählen äußere analoge Versuche. `minimum_step_s` und `maximum_step_s` berücksichtigen nur akzeptierte Schritte und sind ohne solche Schritte `null`. `newton_iterations` zählt alle Korrekturen einschließlich Fehlversuchen. `convergence_failures` zählt fehlgeschlagene nichtlineare Lösungen, auch bei erfolgreicher Wiederholung. `digital_events` zählt aufgelöste digitale Wertänderungen im gesamten Modell nach der Initialisierung, unabhängig von der Messauswahl. Die Statistik übernimmt den Endstatus.

## 4. Diagnosen

Das folgende Beispiel zeigt eine erfolgreiche Gegenmaßnahme. Die letzte fatale Diagnose eines abgebrochenen Laufs muss die Ursache mit `severity = error` und `action = abort` benennen, soweit das Speichermedium noch beschreibbar ist.

~~~json
{
  "schema_version": 1,
  "entries": [
    {
      "severity": "warning",
      "time_s": 0.00042,
      "code": "NEWTON_STAGNATION",
      "message": "Das skalierte Residuum sinkt nicht mehr.",
      "components": ["D1"],
      "nodes": ["out"],
      "iterations": 18,
      "action": "reduce_timestep"
    }
  ]
}
~~~

`time_s` darf bei einem verworfenen Versuch nach dem letzten akzeptierten Zeitpunkt liegen. Für Fehler vor der Zeitintegration ist es `null`. `components` und `nodes` sind bei fehlender Zuordnung leer. `path` ist ein optionaler Objektpfad in der Eingabe. `code` ist der stabile Schlüssel für Programme, `message` die Erklärung für den Anwender.

Bei einem Solverfehler bezeichnet `time_s` nach Möglichkeit den Zeitpunkt der betroffenen Rechnung, auch bei einem internen Halbschritt. Bei Abbruch durch den Anwender oder ausgeschöpftem Schrittbudget gilt der letzte akzeptierte Zeitpunkt. Zu einem Knoten führt die Diagnose alle dort angeschlossenen Bauteile auf. Ein Zweig verweist auf das zugehörige Bauteil. Bei einem eindeutig bestimmten Anschluss enthält `path` dessen Eingabepfad, etwa `components[2].pins.Y`.

Bei einem fehlgeschlagenen oder abgebrochenen Lauf enthält `simulation.log` zusätzlich eine Zeile mit dem Präfix `Failure ` und einem JSON-Objekt. Es enthält `code`, `time_s`, `components`, `nodes` und die bekannten Anschlüsse in `pins`, beispielsweise `["U1A.Y"]`. Diese Zeile bleibt auch bei `diagnostics = false` erhalten.

| Code | Typische Reaktion |
|---|---|
| `INVALID_INPUT`, `UNSUPPORTED_FEATURE` | Eingabe oder fehlende Fähigkeit an der betroffenen Stelle melden |
| `SINGULAR_MATRIX` | Unbestimmte oder widersprüchliche Gleichungen eingrenzen |
| `NEWTON_STAGNATION`, `TIME_ERROR` | Versuch verwerfen, kleinere Schrittweite testen |
| `THRESHOLD_FALLBACK` | Warnung bei ungenauer Flankenzeit. Die Simulation verwendet das gültige Schrittende und fasst die Fälle pro Ursache mit Anzahl und erstem Zeitpunkt zusammen. |
| `STEP_UNDERFLOW`, `BUDGET_EXCEEDED` | Lauf mit letztem gültigem Zustand beenden |
| `DELTA_LIMIT`, `DRIVER_CONFLICT` | Beteiligte Netze und Treiber aufführen |
| `MODEL_RANGE`, `TIMING_VIOLATION` | Modellgrenze oder verletztes Zeitfenster benennen |

`diagnostics = false` deaktiviert nur die strukturierte Datei. Status, Log und Rückgabewert bleiben verfügbar.
