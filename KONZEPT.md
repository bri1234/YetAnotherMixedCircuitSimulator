# YetAnotherCircuitSim – Konzept und Implementierungsplan

**Stand 28. Dezember 2026 · Implementierter Prototyp und weitere Abnahme**

YetAnotherCircuitSim soll gemischte Schaltungen aus TTL- und CMOS-ICs, analogen ICs und diskreten Bauteilen auf Leiterplattenebene simulieren. **Oberstes Ziel ist eine robuste Transientensimulation.** Auch bei ungünstigen Modellen soll der Anwender erkennen können, warum die simulierte Zeit kaum voranschreitet und welche Bauteile er untersuchen sollte.

Der Rechenkern und die Desktop-Oberfläche sind in **Rust** implementiert. Die [Kurzanleitung](README.de.md) beschreibt den Start, der [Umsetzungsstand](UMSETZUNG.md) dokumentiert Annahmen und Grenzen. Der [Vergleichsbericht](VERGLEICH.md) enthält Messwerte für die Abnahme. Eine allgemeine Verbesserung gegenüber ngspice ist bisher nicht nachgewiesen.

**Lesehilfe.** Abschnitt 2 beschreibt den Weg vom KiCad-Schaltplan zur Simulation und die Desktop-Oberfläche. Abschnitt 3.2 erläutert die Bauteilgleichungen, Abschnitt 3.3 die Auswahl der Splines und Abschnitt 3.5 die Eingabe mit JSON-Beispielen. Die Abschnitte 3.6 und 3.7 zeigen, wie aus Datenblättern digitale Modelle entstehen und wie der Modellcompiler sie prüft. Abschnitt 4 behandelt die numerische Stabilität und die Ereignisfolge. Abschnitt 5 ordnet die Umsetzung und Abnahmetests den Meilensteinen zu.

### Spezifikationen und Beispiele

Die Schnittstellen der Version 1 sind in drei Dokumenten festgelegt. Sie beschreiben den Zielzustand der Implementierung. Die Implementierung nutzt die gemeinsam versionierten Schemas und die Beispieldaten als Referenz.

| Dokument | Inhalt |
|---|---|
| [INPUT_FORMAT.md](INPUT_FORMAT.md) | Schaltung, Quellen, Simulationsauftrag, Anfangsbedingungen, Solverparameter und CLI |
| [MODEL_FORMAT.md](MODEL_FORMAT.md) | Analoge und digitale Bibliotheken, Spline-Daten, Funktionsblöcke, Zeit- und Familienprofile |
| [OUTPUT_FORMAT.md](OUTPUT_FORMAT.md) | Messkanäle, Zeitraster, CSV, Metadaten, Statistik, Diagnosen und Abbruchverhalten |

Die [JSON-Schemas](schemas/) beschreiben die maschinenprüfbare Struktur. Die Spezifikationen ergänzen die fachlichen Regeln. Die [Beispiele](examples/) reichen vom Spannungsteiler bis zum belasteten CMOS-Gatter. Der [Prüfer](tools/check_formats.py) testet die Beispieldaten unabhängig vom geplanten Simulator.

## 1. Was als Erfolg zählt

Eine Simulation gilt als erfolgreich, wenn sie die angeforderte Endzeit erreicht, die Gleichungen innerhalb der Toleranzen erfüllt und die für den Test relevanten Spannungen, Ströme und Schaltzeiten korrekt wiedergibt. Ein abgebrochener Lauf bleibt auch mit einer guten Diagnose ein abgebrochener Lauf.

| Priorität | Anforderung | Nachweis |
|---|---|---|
| 1 | Fortschritt mit einem gemeinsamen Satz von Standardeinstellungen | Anteil vollständig gelöster Testfälle, verworfene Schritte, kleinster Schritt, Laufzeit |
| 2 | Elektrisch plausible Ergebnisse | Vergleich mit analytischen Lösungen, Datenblattwerten und verfeinerten Zeitrastern |
| 3 | Verständliche Fehler | Reproduzierbarer Abbruch mit Zeitpunkt, Ursache und betroffenen Netzen oder Bauteilen |
| 4 | Effiziente Modellierung | Eine Logikbeschreibung mit verschiedenen elektrischen Familienprofilen verwenden |
| 5 | Skalierbarkeit | Laufzeit und Speicherbedarf für wachsende Analog- und Digitalanteile messen |

Der erste vollständige Demonstrator ist ein **TTL-Zähler mit RC-Reset und einem Transistorausgang für eine LED**. Er verbindet eine langsame analoge Rampe, eine digitale Schaltschwelle, schnelle Zählereignisse und eine nichtlineare Last. Ein zweiter Test mit einem rückgekoppelten Schmitt-Trigger prüft die Kopplung in beiden Richtungen.

**Dauerhafte Architekturentscheidung.** Digitale ICs werden direkt aus Datenblattfunktionen, Zustandsregeln und wiederverwendbaren Funktionsblöcken beschrieben. Der eigene Modellcompiler verarbeitet diese Beschreibungen. Alle für die digitale Simulation benötigten Funktionen laufen im Rust-Kern.

**Schaltplaneingabe mit KiCad 10 oder 11.** Der Anwender erstellt und pflegt die zu simulierende Schaltung in einer dieser beiden Hauptversionen. YetAnotherCircuitSim übernimmt die Schaltung aus dem gespeicherten Schaltplan oder einer exportierten KiCad-Netzliste. Eine manuelle Zweiteingabe der Verdrahtung entfällt. Andere KiCad-Versionen liegen außerhalb des vorgesehenen Kompatibilitätsumfangs.

Die erste Version des Rechenkerns läuft eigenständig über die CLI. Die Desktop-Oberfläche entsteht in vier eigenen Meilensteinen. Vollständige SPICE-Kompatibilität und Transistoren auf Halbleiterprozessebene bleiben außerhalb des ersten Umfangs.

## 2. Aufbau des Simulators

~~~text
KiCad-Schaltplan oder KiCad-Netzliste
                     │
           Import und Pinzuordnung
                     │
Schaltung + Bauteilbibliothek + Analyseauftrag
                     │
          Einlesen und Validieren
                     │
           Schaltung kompilieren
                     │
      ┌──────────────┴──────────────┐
      │                             │
 Analoger Solver ←→ Pinmodelle ←→ Digitale Ereignisse
      │                             │
      └──────────────┬──────────────┘
                     │
      Gemeinsame Zeit- und Zustandsverwaltung
                     │
       Messwerte, Fortschritt und Diagnose
~~~

Der Schaltungscompiler löst Bauteilnamen, Einheiten, Pinbelegungen und Modellverweise auf. Er erkennt fehlende Massebezüge, offene Eingänge und widersprüchliche ideale Quellen, soweit die Topologie das erlaubt. Er meldet potenziell schwebende Knoten und unterscheidet dabei Gleichstrombetrieb und vorgegebene Anfangszustände.

### Vom KiCad-Schaltplan zur Simulation

Der gespeicherte KiCad-Schaltplan ist die maßgebliche Quelle für Bauteile und Verbindungen. Der Import liest die Quelldateien ausschließlich. Zusätzliche Simulationsangaben bleiben im Simulatorprojekt erhalten.

1. **Schaltung öffnen.** In der GUI oder über die CLI wählt der Anwender den Hauptschaltplan (`.kicad_sch`) aus. Im ersten Ausbauschritt erzeugt der Simulator im Hintergrund mit `kicad-cli sch export netlist --format kicadxml` eine Netzliste. Eine bereits exportierte XML-Netzliste lässt sich auch ohne lokale KiCad-Installation importieren.
2. **Bauteile zuordnen.** Der Importer übernimmt Referenzbezeichner, Symbolnamen, Werte, Pinnummern und Netze. Er fasst die Teile eines ICs einschließlich seiner Versorgungspins zu einer Instanz zusammen. So werden beispielsweise U1A bis U1D den vier Gattern desselben 74HC00 zugeordnet. Lokale Netze verschiedener Hierarchieblätter bleiben getrennt.
3. **Simulationsangaben ergänzen.** Der Anwender prüft Massebezug, Modellzuordnung und Signalquellen. Der Importer meldet unklare Werte, fehlende Modelle und nicht zugeordnete Pins mit Blatt, Bauteil und Anschluss. Er lässt betroffene Bauteile nicht stillschweigend weg.
4. **Prüfen und simulieren.** Der Import erzeugt eine Schaltungsbeschreibung gemäß [INPUT_FORMAT.md](INPUT_FORMAT.md). Der separate Auftrag `simulation.yacs_sim` legt Analyse und Messsignale fest. Die vorhandenen JSON-Schaltungen bleiben als reproduzierbare Testfälle und für automatisierte Läufe nutzbar.
5. **Änderungen übernehmen.** Nach einer Änderung in KiCad speichert der Anwender den Schaltplan und aktualisiert den Import. Bei einer extern exportierten Netzliste muss diese zuvor neu erzeugt werden. Der Simulator zeigt hinzugefügte, entfernte und geänderte Bauteile und Netze an. Eindeutige Zuordnungen bleiben erhalten. Ungültige Modell- oder Messverweise müssen vor dem nächsten Lauf geklärt werden.

Für die interaktive Ansicht liest der Simulator die Geometrie und die eingebetteten Symbole direkt aus den `.kicad_sch`-Dateien. Die KiCad-Netzliste bleibt maßgeblich für die elektrischen Verbindungen. Blattinstanz, Symbolreferenz und Pinnummer verbinden die Zeichnung mit den Messgrößen. Bei einem reinen XML-Import wird die Ansicht automatisch aus der Netzliste erzeugt. Eine nachträglich verknüpfte KiCad-Zeichnung hat Vorrang.

### Aufteilung der Netze

- **Rein digital** bleiben Verbindungen mit kompatiblen Pegeln und bekannter, unkritischer Last. Interne Gatter werden nur bei Ereignissen ausgewertet.
- **Analog** bleiben diskrete Bauteile, analoge ICs und Netze mit RC-Gliedern, Pull-ups, Open-Collector-Ausgängen, möglichen Treiberkonflikten oder relevanter Versorgungskopplung.
- **Gemischte Verbindungen** erhalten elektrische Pinmodelle. Bei unklarer Pegelverträglichkeit wird das Netz elektrisch berechnet. Anwender können einzelne Netze ausdrücklich als analog markieren.

Beispielsweise darf der Ausgang eines Zählers intern digital bleiben. Sein Anschluss an einen Basiswiderstand benötigt ein elektrisches Ausgangsmodell, damit der Basisstrom den HIGH-Pegel beeinflussen kann. Der Compiler protokolliert die Zuordnung für jedes Netz.

### Rust und Datenhaltung

Ein Cargo-Workspace beginnt mit einer Bibliothek für den Rechenkern und einer kleinen Kommandozeilenanwendung. Die folgenden Grenzen sind zunächst Module. Eine Aufteilung in weitere Crates erfolgt bei Bedarf.

| Modul | Aufgabe |
|---|---|
| `netlist` | Eingabe, Validierung, typisierte IDs für Knoten und Bauteile, kompiliertes Netz |
| `models` | Kennlinien, Ableitungen, Ladungen, Bauteile und wiederverwendbare Familienprofile |
| `analog` | Knotenanalyse, Matrixaufbau, Arbeitspunkt, Newton-Verfahren und Integration |
| `model_compiler` | Ausdrücke, Tabellen, Blockverschaltung und Pinbelegung prüfen und in ausführbare Modelle übersetzen |
| `digital` | Vierwertige Logik, parametrierbare Rust-Blöcke, Treiberauflösung, Ereigniswarteschlange und Zustandsautomaten |
| `simulation` | Gemeinsame Zeit, Ereignisgrenzen, Annahme und Verwerfen von Schritten |
| `diagnostics` | Residuen, Laufzeitstatistik, Fehlermeldungen und Reproduktionsdaten |

Für den eigenen Rechenkern gilt zunächst `#![forbid(unsafe_code)]`. Eine sichere Rust-Implementierung mit pivotierter LU-Zerlegung dient als Referenz für kleine Systeme. Die Schnittstelle zum linearen Solver trennt Matrixstruktur, numerische Faktorisierung und Rückwärtseinsetzen. Später wird ein dünnbesetzter Solver gegen die Referenz getestet. Ein nativer Solver wie KLU kommt bei messbarem Vorteil über eine getrennte, geprüfte Schnittstelle infrage.

Die Simulation verwendet `f64` und intern SI-Einheiten. Unveränderliche Kennlinien werden gemeinsam genutzt. Zustände, zuletzt benutzte Spline-Abschnitte und Zeitverläufe gehören zur jeweiligen Instanz. Gleichartige Bauteile liegen gruppiert in Arrays. Der Compiler berechnet die Positionen ihrer Matrixeinträge vor. Änderungen an Werten dürfen keine veraltete numerische Faktorisierung weiterverwenden.

### Desktop-Oberfläche mit Rust und egui

Eine eigene Desktop-Anwendung im Cargo-Workspace verwendet **Rust und egui**. Sie greift wie die CLI auf die Simulatorbibliothek zu. Der Rechenkern hat keine Abhängigkeit von der Oberfläche. Die Anwendung kann gespeicherte Ergebnisse auch ohne installierte Modellbibliothek oder erneute Simulation öffnen.

~~~text
┌───────────────────────────────────────────────────────────────┐
│ Projekt öffnen      Start   Pause   Fortsetzen   Abbrechen    │
├──────────────────┬────────────────────────────────────────────┤
│ Schaltung        │ Analoge Kurven      V(clk)     V(out_n)    │
│ Auftrag          ├────────────────────────────────────────────┤
│ Modelle          │ Digitale Spuren     U1A.Y      Q[7:0]      │
│ Messsignale      ├────────────────────────────────────────────┤
│                  │ Gemeinsame Zeitachse und Messcursor A/B    │
├──────────────────┴────────────────────────────────────────────┤
│ Meldungen    Konvergenz    Statistik    Protokoll             │
├───────────────────────────────────────────────────────────────┤
│ Laufstatus    simulierte Zeit / Endzeit    letzter Zeitschritt│
└───────────────────────────────────────────────────────────────┘
~~~

#### Sprache der Oberfläche

Die GUI unterstützt Deutsch und Englisch. Sie erkennt die Systemsprache beim Start und erlaubt den Wechsel unter **Einstellungen → Sprache** auch ohne geöffneten Auftrag. Eine manuelle Auswahl gilt sofort und bleibt pro Benutzer gespeichert. Die Übersetzungen liegen in [de.toml](gui/locales/de.toml) und [en.toml](gui/locales/en.toml) und werden beim Kompilieren in die Anwendung eingebunden. Fehlende Übersetzungen und unbekannte Systemsprachen fallen auf Englisch zurück. Der Rechenkern, die Modell- und Dateiformate und die technischen Meldungscodes bleiben sprachunabhängig.

#### G1 – Signalansicht (Waveform Viewer)

Der Anwender öffnet einen [Ergebnisordner](OUTPUT_FORMAT.md), wählt links Signale aus und ordnet sie als Kurven oder digitale Spuren an. Ein gemeinsamer Zeitbereich hält alle Spuren beim Zoomen und Verschieben synchron. Beim [belasteten CMOS-Inverter](examples/mixed/simulation.yacs_sim) lässt sich so die interne Umschaltung von `U1A.Y` mit dem Spannungsverlauf an `V(out_n)` vergleichen.

- **Messen.** Zwei verschiebbare Cursor zeigen die Werte an A und B, die Zeitdifferenz und je nach Kanal ΔU oder ΔI. Für einen von null verschiedenen Abstand zeigt die Oberfläche zusätzlich den Kehrwert des absoluten Abstands. Er entspricht der Frequenz, wenn die Cursor genau eine Periode markieren. Abgeleitete Kurven wie `V(in) - V(out)` werden aus vorhandenen Kanälen gleicher Einheit berechnet.
- **Digitalwerte.** Digitale Spuren halten ihren Wert bis zum nächsten Ereignis. Busse lassen sich binär, hexadezimal oder dezimal anzeigen. Bei unbekannten oder hochohmigen Bits bleibt das Bitmuster mit `X` und `Z` sichtbar. Gleichzeitige Ereignisse lassen sich nach Ereignisrunde auflösen.
- **Große Messreihen.** Bei Millionen von Messpunkten ermittelt die Ansicht pro sichtbarer Pixelspalte den ersten und letzten Wert sowie Minimum und Maximum in zeitlicher Reihenfolge. Kurze gespeicherte Spitzen bleiben sichtbar. Eng benachbarte digitale Wechsel erhalten eine Aktivitätsmarkierung. Beim Hineinzoomen und für Messungen nutzt die Ansicht die gespeicherten Einzelwerte. Die Verdichtung betrifft nur die Darstellung.
- **Unvollständige Läufe.** Status und letzter bestätigter Zeitpunkt sind stets sichtbar. Die Ansicht zeigt nur vollständig geschriebene Daten. Zwischen zwei Messpunkten interpoliert sie analoge Cursorwerte linear. Bei digitalen Signalen gilt der letzte Zustand. Sie interpoliert weder über Sprünge noch über das Ende eines abgebrochenen Laufs hinaus.

#### G2 – Simulationssteuerung und Live-Diagnose

Die Oberfläche lädt Schaltung und Auftrag, prüft die Eingabe mit denselben Regeln wie die CLI und lässt Zeitgrenzen, Toleranzen, Verfahren und Messkanäle bearbeiten. Beim Start erhält der Rechenkern eine Kopie des Auftrags mit allen verfügbaren Messkanälen. Die Auswahl in der Oberfläche steuert die sichtbaren Kurven und wirkt auch während des Laufs sofort.

Ein eigener Arbeitsthread führt die Simulation aus. Start, Pause, Fortsetzen und Abbruch erfolgen über Steuerbefehle. Eine Pause wird an einer konsistenten Schritt- oder Ereignisgrenze bestätigt und bewahrt die Integrationshistorie sowie vorgemerkte Ereignisse. Beim Abbruch bleibt der letzte gültige Zustand auswertbar. Der Pausenzustand gehört zur laufenden Sitzung. Das Dateiformat der Version 1 führt den Lauf bis zum Abschluss weiter als `running`.

Die Live-Ansicht übernimmt Messwerte blockweise. Bei langsamer Anzeige darf sie Bildschirmaktualisierungen zusammenfassen. Die gespeicherten Ergebnisse bleiben vollständig. Die Statusleiste zeigt die simulierte Zeit, ihren Anteil an der Endzeit und die letzte akzeptierte Schrittweite.

**Fehlersuche.** Auf derselben Zeitachse erscheinen die versuchte Schrittweite, Newton-Iterationen und verworfene Versuche. Ein Klick auf eine Meldung markiert den betroffenen Zeitpunkt, die bekannten Netze und Bauteile. Liegt der Fehlversuch hinter dem letzten gültigen Punkt, bleiben beide Zeitpunkte unterscheidbar. Für diese Verlaufskurven liefert der Solver während der Sitzung pro Versuch Startzeit, Zielzeit, Iterationszahl, Annahme oder Ablehnung und gegebenenfalls den Grund. Die Summen in `statistics.json` reichen dafür nicht aus. Beim erneuten Öffnen zeigt G1 nur die tatsächlich gespeicherten Messwerte, Meldungen und Statistiken.

#### G3 – Modelleditor

Der Editor öffnet [JSON- und TOML-Bibliotheken](MODEL_FORMAT.md). Für eine Kennlinie zeigt er die Stützpunkte, den interpolierten Verlauf und die erste Ableitung mit Einheiten an. Bei einer Diode lassen sich Strom und differentieller Leitwert nebeneinander prüfen. Der Anwender verschiebt Punkte oder gibt Werte direkt ein. Der Modellcompiler prüft nach jeder Änderung Einheiten, Reihenfolge, Monotonie und die jeweils geforderten physikalischen Bedingungen.

Änderungen bleiben bis zum Speichern in einer Arbeitskopie und können rückgängig gemacht werden. Fehler verweisen auf die betroffene Tabellenzeile oder den Pin. Erst ein gültiges Modell darf die aktive Bibliotheksdatei ersetzen. Ein laufender Auftrag behält seine bisherige Modellversion.

Die Desktop-Anwendung bietet „KiCad-Schaltplan öffnen“, „Netzliste importieren“ und „Schaltung aktualisieren“ an. Änderungen an Symbolen und Verdrahtung erfolgen in KiCad. Ein eigener Schaltplaneditor ist nicht vorgesehen.

#### G4 – Interaktive KiCad-Schaltplanansicht

Ein **eigener Vektor-Renderer in Rust und egui** zeichnet den Schaltplan aus einem gemeinsamen Modell für Anzeige und Mausauswahl. Der SVG-Export von KiCad dient bei Bedarf als visuelle Referenz für Tests. Im Betrieb ist kein SVG-Export erforderlich.

Die Standardansicht orientiert sich am hellen KiCad-Farbschema mit grünen Leitungen und Verbindungspunkten, dunkelroten Symbolkonturen und Anschlüssen, hellgelben Symbolfüllungen und gut lesbaren Beschriftungen. Entscheidend sind korrekte Anschlusspositionen, eindeutig erkennbare Verbindungen und lesbare Texte. Eine pixelgenaue Übereinstimmung mit KiCad ist kein Abnahmekriterium.

Schaltplan und Zeitdiagramme erscheinen standardmäßig übereinander mit verschiebbarem Trenner. Beide Ansichten lassen sich einzeln vergrößern. Ein Klick auf eine Leitung wählt die Netzspannung oder das verfügbare Digitalsignal, ein Klick auf ein Bauteil oder einen Anschluss den zugehörigen Strom. Pfeile zeigen die positive Stromrichtung. Messspitzen und Kurven verwenden dieselbe Farbe und Beschriftung. Die optionale Einfärbung nach Messwerten lässt sich jederzeit auf die KiCad-Farben zurücksetzen.

#### Automatische Ansicht für Netzlisten

Bei YACS-Aufträgen ohne verknüpfte Zeichnung ermittelt die Oberfläche aus den Anschlussrichtungen den Signalfluss. Quellen, Logik und Lasten werden in Spalten angeordnet. Versorgungsanschlüsse, Masse und vertikale Lastzweige werden getrennt behandelt. Leitungen verlaufen rechtwinklig. Bei Platzkonflikten verbinden gleichnamige Netzbeschriftungen die Leitungsenden. Der Simulator verwendet dieselben Messkanäle wie bei der KiCad-Ansicht. Die Anordnung wird beim Laden im Speicher berechnet und lässt sich nicht von Hand bearbeiten.

### Verbindliche Entwicklungsregeln

1. **Gut strukturierter Code.** Module haben klar abgegrenzte Aufgaben und kleine Schnittstellen. Einlesen, Modellübersetzung, Berechnung und Ausgabe bleiben getrennt. Zusammengehörige Daten und ihre Prüfungen liegen beieinander.
2. **KISS, wo immer möglich.** Für eine Anforderung wählen wir die einfachste korrekte Lösung. Zusätzliche Abstraktionen, Abhängigkeiten oder Optimierungen brauchen einen konkreten Anlass, etwa einen zweiten Anwendungsfall oder einen gemessenen Engpass.
3. **Englische Kommentare.** Sämtliche Kommentare im Quellcode, Dokumentationskommentare und Docstrings werden auf Englisch verfasst. Das gilt auch für Tests und Hilfsskripte. Die Projektdokumentation bleibt deutsch.
4. **Alle Funktionen und Strukturen dokumentieren.** Jede Funktion, Methode und Datenstruktur einschließlich privater Hilfsfunktionen, Structs und Enums erhält unmittelbar an der Definition einen englischen Dokumentationskommentar. Er erläutert Zweck und bei Bedarf Einheiten, Invarianten, Seiteneffekte und Fehlerfälle. In Rust verwenden wir `///`, in Python Docstrings.
5. **Für Menschen lesbarer Quellcode.** Aussagekräftige Namen, überschaubare Funktionen, explizite Einheiten und nachvollziehbare Zwischenergebnisse machen den Rechenweg prüfbar. Numerische Sonderfälle werden begründet. Für Rust gehören `cargo fmt --check`, `cargo clippy --all-targets` und `cargo test` zur Abnahme, sobald der Workspace existiert.
6. **Lokales Git-Repository und Meilenstein-Commits.** Die Projektwurzel ist ein lokales Git-Repository. Nach jedem bestandenen Meilenstein (M0 bis M7, K1 und G1 bis G3) wird der geprüfte Stand in einem eigenen Commit mit englischer Commit-Nachricht gesichert. Die Nachricht benennt den Meilenstein und das erreichte Ergebnis, beispielsweise `M1: Implement and verify adaptive RC transients`. Vor dem Commit prüfen wir die Änderungen, die zugehörigen Tests, Kommentare und Dokumentation. Ein Zwischenstand gilt nicht als abgeschlossener Meilenstein. Bei paralleler Umsetzung erhält jeder Meilenstein einen getrennten Commit.

## 3. Elektrische und digitale Modelle

### 3.1 Strom, Ladung und Zustand

Ein elektrisches Modell liefert für jeden Anschluss den leitenden Strom `I`, die Ladung `Q` und deren Ableitungen nach den unabhängigen Spannungen. Zusätzliche Zustandsgrößen `s` beschreiben etwa Speicherwirkungen, Hysterese oder eine laufende Ausgangsflanke. Die positive Stromrichtung zeigt in das Bauteil.

$$
i_k = I_k(v,s) + \frac{dQ_k(v,s)}{dt}
$$

Bei abgeschlossenen Mehrpolmodellen müssen sich alle Anschlussströme und die zugeordneten Anschlussladungen jeweils zu null summieren. Dazu gehören die Versorgungsanschlüsse. Für Spulen kommen Flussverkettung und Zweigstrom hinzu. Ein statischer Spline allein kann weder die Vorgeschichte eines Flipflops noch die Bandbreite eines Operationsverstärkers darstellen.

| Bauteil | Erstes Modell | Mögliche Erweiterung |
|---|---|---|
| Widerstand, Kondensator | Konstanter Leitwert, lineare Ladung | Nichtlineare Strom- oder Ladungskennlinie |
| Diode | Monotone Stromkennlinie mit endlicher Seriensteigung | Sperrschichtladung, Erholung |
| Bipolartransistor | Vereinfachtes Ebers-Moll-Modell mit zwei 1D-Kennlinien | Ladungsspeicherung und Ausgangsleitwert |
| MOSFET | Stromfeld über Gate-Source- und Drain-Source-Spannung, Body-Diode | Anschlussladungen und Substrateinfluss |
| Komparator, Operationsverstärker | Endliche Verstärkung, Ausgangsgrenzen und Ausgangswiderstand | Dominanter Pol, Slew-Rate und Strombegrenzung |
| Digital-IC | Ereignisgesteuerte Funktion mit elektrischen Pins | Analoger Gattermodus für Oszillatoren und linearen Betrieb |

### 3.2 Wie aus Bauteilen Gleichungen werden

Für einen Zweipol mit den Anschlüssen $p$ und $n$ gilt $u=V_p-V_n$. Ein positiver Zweigstrom fließt von $p$ nach $n$. Der Solver addiert ihn zur Bilanz von $p$ und zieht ihn bei $n$ ab. Die beiden Beiträge entstehen aus derselben Auswertung. So bleibt die Strombilanz auch während der Newton-Iteration konsistent.

| Modell | Eingaben und Gleichungen | Was der Solver daraus erhält |
|---|---|---|
| Ohmscher Widerstand | $R>0$, $I=u/R$ | Konstanter Leitwert $1/R$ |
| Kondensator | $Q=Cu$ oder Tabelle $Q(u)$ | Ladungsänderung und differentielle Kapazität $dQ/du$ |
| Diode | Vorwärts- und Sperrkennlinie $I_D(u)$, optional $Q_D(u)$ | Leitungsstrom, differentieller Leitwert und kapazitiver Strom |
| Spule | Zweigstrom $i$, Flussverkettung $\Psi(i)$ und Serienwiderstand $R_s$ | Zusätzliche Gleichung $u=R_s i+d\Psi/dt$ |
| Ideale Spannungsquelle | Vorgegebene Spannung $u_s(t)$ | Zusätzlicher Zweigstrom und Zwangsbedingung $u=u_s(t)$ |

Bei einem nichtlinearen Kondensator ist die Unterscheidung zwischen Ladung und Kapazität entscheidend. Liegt eine Tabelle der **differentiellen** Kapazität vor, berechnet der Modellgenerator die Ladung durch Integration.

$$
Q(u)=Q(u_0)+\int_{u_0}^{u} C_{\mathrm{diff}}(v)\,dv
$$

Das Produkt $u\,C_{\mathrm{diff}}(u)$ würde im Allgemeinen eine andere Kennlinie ergeben. Für eine konstante Kapazität stimmen beide Darstellungen bei $Q(0)=0$ überein.

**Bipolartransistor.** Beim generischen NPN-Modell beschreiben zwei Diodenkennlinien die Übergänge Basis–Emitter und Basis–Kollektor. Mit $F=I_{BE}(V_B-V_E)$, $R=I_{BC}(V_B-V_C)$ und den Transportfaktoren $\alpha_F,\alpha_R$ ergeben sich die Anschlussströme

$$
I_C=\alpha_F F-R,\qquad I_E=-F+\alpha_R R,\qquad I_B=-(I_C+I_E).
$$

Beide Übergänge können gleichzeitig leiten. So entsteht der Übergang in die Sättigung ohne abrupten Wechsel der Modellgleichung. Die Faktoren und Kennlinien müssen gemeinsam kalibriert werden. Ohne gespeicherte Ladung ist die Ausschaltverzögerung nach tiefer Sättigung nur eingeschränkt vorhersagbar.

**MOSFET.** Ein Tabellenmodell liefert $I_D(V_{GS},V_{DS})$ und die partiellen Ableitungen nach beiden Spannungen. Das Modell legt fest, ob die Body-Diode bereits in der Tabelle enthalten ist. Für dynamische Mehrpolmodelle werden die unabhängigen Anschlussladungen ausgewertet und die verbleibende Ladung aus der Summenbedingung berechnet.

**Analoge ICs.** Ein einfaches OPV-Modell nutzt eine interne Spannung $z$ mit der Zeitkonstante $\tau$. Der Differenzeingang $u_d$ steuert sie über $\tau\,\dot z=A_0u_d-z$. Eine begrenzte Änderungsrate und eine glatte Sättigungskennlinie ergänzen das Modell. Die Ausgangsstufe treibt die Last über einen endlichen Ausgangswiderstand. Ein Komparator kann dagegen bei einer Schwellenüberquerung ein verzögertes Ereignis auslösen. Ein Schmitt-Trigger speichert zusätzlich die zuletzt aktive Schaltschwelle bzw. den Ausgangszustand.

### 3.3 Auswahl und Verwendung von Splines

Für monotone eindimensionale Daten ist **PCHIP** vorgesehen, ein formtreuer kubischer Hermite-Interpolant mit stetiger erster Ableitung. Stückweise lineare Interpolation bleibt als Vergleich verfügbar. Lineare Elemente werden direkt ausgewertet. Für mehrdimensionale Felder werden Monotonie und partielle Ableitungen gesondert geprüft.

| Verfahren | Eigenschaft | Einsatz im Simulator |
|---|---|---|
| Stückweise linear | Stetiger Wert, Sprünge der Steigung an den Stützstellen | Einfache Referenz, lineare Abschnitte und Vergleich bei Konvergenzproblemen |
| PCHIP | Stetiger Wert und stetige erste Ableitung ($C^1$), erhält die Monotonie der Daten | Standard für Diodenströme, Ladungskennlinien und monotone Treiberkennlinien |
| Kubischer Hermite-Spline mit vorgegebenen Steigungen | $C^1$ bei gemeinsamen Knotenableitungen, Form hängt von den Steigungen ab | Bekannte Kleinsignalparameter, definierte Randsteigungen und zeitliche Flanken. Steigungen begrenzen und anschließend prüfen |
| Natürlicher kubischer Spline | Auch die zweite Ableitung ist stetig ($C^2$), Überschwingen möglich | Vergleich für glatte Daten. Für passive Kennlinien nur nach Prüfung des gesamten Verlaufs |
| Akima-Spline | Lokale Schätzung der Steigungen, keine allgemeine Monotoniegarantie | Kandidat für unregelmäßig verteilte Messwerte mit echten lokalen Extrema |
| B-Splines | Basis für anpassbare Kurven und Flächen, Glätte abhängig von Grad und Knoten | Spätere Glättung verrauschter Messreihen und Anpassung mehrdimensionaler Kennfelder mit Nebenbedingungen |

**Entscheidungsregel.** Bei bekannten linearen Gesetzen genügt die Formel. Für physikalisch monotone Tabellen beginnen wir mit PCHIP. Sind zusätzlich verlässliche Ableitungen bekannt, lohnt sich ein kontrollierter Hermite-Spline. Bei verrauschten Messwerten werden zunächst Ausreißer, Messbedingungen und gegebenenfalls die Glättung geprüft. PCHIP interpoliert jeden Stützpunkt und übernimmt deshalb auch Messfehler. Ein Bauteil mit physikalisch negativer differentieller Leitfähigkeit braucht ein eigenes Profil.

#### Auswertung und Prüfung eines Abschnitts

Mit $t=u-u_i$ und $0\leq t\leq u_{i+1}-u_i$ speichert der Compiler pro Abschnitt vier Koeffizienten.

$$
f(u)=a_i+t(b_i+t(c_i+t d_i)),\qquad
f'(u)=b_i+t(2c_i+3t d_i),\qquad f''(u)=2c_i+6t d_i.
$$

Bei einer Diode ist $f$ der Strom und $f'$ der differentielle Leitwert. Für die Newton-Iteration bei $u_k$ ergibt sich die lokale Ersatzschaltung aus dem Leitwert $G_k=f'(u_k)$ und dem parallelen Strom $I_{\mathrm{eq}}=f(u_k)-G_k u_k$. Ein stetiges $G_k$ vermeidet einen Sprung der Jacobi-Matrix beim Wechsel des Abschnitts. Eine große Steigung kann trotzdem eine Begrenzung der Newton-Korrektur erfordern.

Die folgenden Prüfungen gehören zum Modellcompiler und zur Auswertung.

1. Beim Laden endliche Werte, Einheiten und streng aufsteigende Stützstellen prüfen. Physikalische Bedingungen wie Passivität oder Monotonie gelten je nach Bauteil.
2. Koeffizienten vorberechnen. Funktionswert und Ableitung aus demselben Polynom bestimmen. Die abschnittsweise zweite Ableitung kann später die Schrittbegrenzung unterstützen.
3. Das Verhalten an beiden Bereichsgrenzen explizit festlegen. Bei der Diode oberhalb des letzten Punkts mit physikalisch begründeter Steigung linear fortsetzen. Bereichsüberschreitungen statistisch erfassen.
4. Bei automatisch erzeugten Tabellen den Fehler von Funktionswert **und** Steigung kontrollieren. Glatte Kennlinien können weiterhin sehr steif sein.
5. Für monoton steigende kubische Abschnitte das Minimum von $f'$ an beiden Enden und an einer gegebenenfalls inneren Nullstelle von $f''$ prüfen. Damit lassen sich auch kurze Bereiche negativer Steigung finden. Bei passiven Zweipolen zusätzlich $uI(u)\geq0$ und bei gewöhnlichen Kapazitäten $Q'(u)\geq0$ verlangen.
6. Bei linearer Fortsetzung den Endwert und die Endsteigung übernehmen. Soll eine andere Steigung gelten, wird sie bereits beim Erzeugen des letzten Hermite-Abschnitts berücksichtigt. Eine flache Fortsetzung kann einen zuvor leitenden Pfad numerisch öffnen.
7. In Kennfeldern neben den Stützstellen auch Zellinneres und Übergänge prüfen. Monotone Einzelkurven entlang einer Achse garantieren keine physikalisch konsistente Fläche. Ableitungen des interpolierten Stroms gegen unabhängige Differenzenquotienten testen.

**Erster Regressionstest.** Eine Quelle mit 0,5 V speist über 1 kΩ eine Diode. Die vier illustrativen Stützpunkte sind in Volt und Mikroampere angegeben.

| Spannung in V | 0,4 | 0,5 | 0,6 | 0,7 |
|---|---:|---:|---:|---:|
| Strom in µA | 1 | 10 | 500 | 10 000 |

Im Intervall von 0,4 bis 0,7 V ergibt sich mit PCHIP genau ein Arbeitspunkt bei rund **491,45 mV**. Ein natürlicher kubischer Spline erzeugt drei Schnittpunkte mit der Lastgeraden. Das Beispiel prüft die Interpolation und die Arbeitspunktsuche. Für ein vollständiges Diodenmodell fehlen insbesondere Sperrbereich und Verhalten nahe null Volt.

### 3.4 Elektrische Profile für TTL und CMOS

Ein Digital-IC kombiniert **Logikfunktion, Zustand, Zeitverhalten, elektrische Eigenschaften und Gehäusebelegung**. Eine NAND-Funktion lässt sich für 74LS00, 74HC00 und 74HCT00 wiederverwenden. Ein Familienprofil liefert die Grundwerte. Abweichende Werte eines ICs haben Vorrang, pinspezifische Angaben stehen an erster Stelle. Der Compiler protokolliert die Herkunft jedes wirksamen Parameters.

- **Eingang** mit Strom- und Ladungskennlinie, Versorgungseinfluss und spezifiziertem Verhalten im unsicheren Spannungsbereich. Garantierte LOW- und HIGH-Grenzen sind keine gemessenen Schaltschwellen. Hysterese erhält nur ein dafür vorgesehenes Modell.
- **Ausgang** mit getrennten Pull-up- und Pull-down-Kennlinien, endlicher Flankenzeit und optionaler Strombegrenzung. Tristate deaktiviert beide Treiber, Open Collector hat keinen aktiven Pull-up. Bei einer erneuten Umschaltung beginnt die nächste Flanke am aktuellen Treiberzustand.
- **Zeitverhalten** mit getrennten Verzögerungen für steigende und fallende Flanken. Die Kalibrierung unter Datenblattlast vermeidet, dass interne Laufzeit und elektrische Flanke doppelt gezählt werden.
- **Datenherkunft** mit Quelle, Versorgung, Last und Gültigkeitsbereich. Geschätzte Werte werden als solche gespeichert. Die Logikfunktion allein enthält keine Angaben zur Treiberstärke oder Schaltschwelle.

Die Bibliothek beginnt mit LS-TTL und HC-CMOS. Innerhalb einer Familie unterscheiden wir Standardeingänge, Schmitt-Trigger, Gegentaktausgänge, Open Collector bzw. Open Drain, Tristate und bidirektionale Pins. Für einen Bustreiber lassen sich Richtung und Ausgangsfreigabe getrennt steuern. Die Eingangsbelastung und Schutzbeschaltung eines hochohmig geschalteten Pins bleiben wirksam. Zusätzliche Profile für HCT, CD4000 und stärkere Treiber folgen nach Datenlage.

Ein TTL-Eingang kann bei LOW merklichen Strom aus dem Pin liefern. Daher benötigt das Eingangsmodell eine vorzeichenrichtige Stromkennlinie. Bei einem CMOS-Eingang dominieren für viele Anwendungen Ladung, Leckstrom und die Versorgungsspannung. Bei einem Eingang im unsicheren Spannungsbereich kann ein Funktionsmodell eine dokumentierte typische Schwelle verwenden und eine Verletzung der garantierten Pegel separat melden. Für die Prüfung von Pegelreserven werden die garantierten Grenzen ausgewertet.

Am Ausgang bezeichnen $I_H$ und $I_L$ die Ströme von der positiven Versorgung zum Ausgang und vom Ausgang zur Masse. Der in die Last gelieferte Strom ist

$$
I_{\mathrm{Last}} = w_H(t) I_H(V_{CC}-V_Y) - w_L(t) I_L(V_Y-V_{GND}).
$$

Die Leitungsströme werden auch an den Versorgungspins verbucht. Die zeitlichen Gewichte liegen zwischen null und eins. Als erste Flankenform eignet sich der kubische Hermite-Verlauf $w(r)=3r^2-2r^3$ für die normierte Zeit $0\le r\le1$. Er beginnt und endet mit Steigung null. Die Spannung am Pin ergibt sich aus dem Stromgleichgewicht mit der Last. Eine feste Spannungsrampe am Pin würde diese Lastabhängigkeit unterdrücken.

### 3.5 Modelle eingeben und in einer Schaltung verwenden

Schaltungen und Analyseaufträge verwenden JSON. Für Bibliotheken akzeptiert der Modellcompiler JSON sowie TOML für die manuelle Eingabe von Tabellen und kommentierten Modellen. Beide Schreibweisen verwenden dasselbe versionierte Datenmodell, dieselben Einheiten und dieselbe Validierung. Die folgenden Beispiele beschreiben das Eingabeformat. Alle Kennlinien und Zeiten darin sind illustrative Werte. Sie dürfen nicht als garantierte Herstellerdaten verwendet werden.

| Ebene | Inhalt | Lebensdauer |
|---|---|---|
| Bibliothek | Benannte Bauteilmodelle, elektrische Familienprofile, Stützpunkte, Herkunft und Gültigkeit | Gemeinsam für mehrere Schaltungen |
| Instanz | Eindeutiger Name, Modellverweis, Zuordnung der Pins zu Netzen, zulässige Parameteränderungen | Einmal je Bauteil im Schaltplan |
| Analyse | Anfangsbedingungen, Zeitbereich, Verfahren und gewünschte Messgrößen | Einmal je Simulationslauf |

Die Zahl in `schema_version` kennzeichnet das Format. Einzelgrößen werden als Zeichenketten mit Einheit eingegeben, etwa `"1 kOhm"`, `"4 pF"` oder `"10 ns"`. Tabellen nennen die Einheit je Achse einmal, danach folgen Zahlenpaare. Der Importer unterscheidet Groß- und Kleinschreibung bei Präfixen und wandelt beispielsweise `uA` in $10^{-6}$ A um. Zahlen ohne Einheit sind nur für dimensionslose Größen oder innerhalb einer deklarierten Tabelle zulässig.

#### Beispiel A – Bibliothek mit einer Diode

Die Datei `analog.yacs_lib` definiert die Stromrichtung von `A` nach `K`. Die Spannung ist $V_A-V_K$. Der Kennlinientyp legt fest, was die Spalten bedeuten. Die lineare Ladungskennlinie beschreibt hier eine konstante Kapazität von 4 pF.

~~~json
{
  "schema_version": 1,
  "models": {
    "D_demo": {
      "kind": "diode",
      "pins": ["A", "K"],
      "source": "illustrative",
      "current": {
        "interpolation": "pchip",
        "units": ["V", "uA"],
        "points": [
          [-5.0, -0.01], [0.0, 0.0], [0.4, 1.0], [0.5, 10.0],
          [0.6, 500.0], [0.7, 10000.0], [0.8, 100000.0]
        ],
        "extrapolation": {"lower": "tangent", "upper": "tangent"},
        "constraints": ["nondecreasing", "passive"]
      },
      "charge": {"kind": "linear", "capacitance": "4 pF"}
    }
  }
}
~~~

`tangent` setzt die Kennlinie mit der Endtangente fort. Für diese Diode ist kein Durchbruch spezifiziert. Eine Extrapolation im Sperrbereich muss deshalb als Überschreitung des Modellbereichs gemeldet werden. Die zusätzlichen Stützstellen ändern die PCHIP-Randsteigungen des Vierpunktbeispiels aus Abschnitt 3.3. Beide Datensätze erhalten getrennte Referenztests.

#### Beispiel B – Schaltung und Analyseauftrag

Die [Schaltung](examples/diode-rc/circuit.yacs_ckt) lädt die Bibliothek relativ zum Verzeichnis der Schaltung. Die Quelle steigt in 1 µs von 0 auf 1 V. Am Knoten `out` liegen ein Kondensator und die Diode parallel. Der Startarbeitspunkt wird bei 0 V berechnet. Der Knick am Ende der Rampe ist eine bekannte Zeitgrenze.

~~~json
{
  "schema_version": 1,
  "libraries": ["../models/analog.yacs_lib"],
  "ground": "0",
  "components": [
    {
      "id": "V1",
      "kind": "voltage_source",
      "pins": {"p":"in","n":"0"},
      "waveform": {"kind":"pwl","units":["us","V"],"points":[[0,0],[1,1],[5000,1]]}
    },
    {"id":"R1","kind":"resistor","pins":{"p":"in","n":"out"},"value":"1 kOhm"},
    {"id":"C1","kind":"capacitor","pins":{"p":"out","n":"0"},"value":"1 uF"},
    {"id":"D1","model":"D_demo","pins":{"A":"out","K":"0"}}
  ]
}
~~~

Der getrennte [Simulationsauftrag](examples/diode-rc/simulation.yacs_sim) bestimmt Verfahren, Endzeit und Kanäle.

~~~json
{
  "schema_version": 1,
  "circuit": "circuit.yacs_ckt",
  "analysis": {
    "kind": "transient",
    "initial": "operating_point",
    "method": "backward_euler",
    "stop": "5 ms",
    "max_step": "50 us"
  },
  "output": {"format":"csv","sampling":"adaptive","analog":["V(in)","V(out)","I(D1.A)"],"digital":[]}
}
~~~

`kind` wählt einen eingebauten Bauteiltyp. `model` verweist auf einen Bibliothekseintrag. Pro Instanz ist genau eine dieser Angaben erlaubt. `max_step` begrenzt den internen Integrationsschritt. Ein später gewünschtes gleichmäßiges Ausgaberaster wird davon getrennt. `I(D1.A)` ist der gesamte in die Anode fließende Strom einschließlich des Ladungsanteils.

#### Beispiel C – Wiederverwendbares Gatter mit elektrischen Pins

Die Bibliothek `logic.yacs_lib` beschreibt ein einzelnes NAND-Gatter mit einem vereinfachten CMOS-Profil für 5 V. Die hochohmigen Eingänge werden hier durch ihre Kapazität und eine angenommene Schaltschwelle beschrieben. Die Ausgangstabellen verwenden die jeweilige Spannung **über dem Treiber** gemäß Abschnitt 3.4.

~~~json
{
  "schema_version": 1,
  "families": {
    "CMOS_demo_5V": {
      "source": "illustrative",
      "supply": "5 V",
      "input": {"capacitance": "4 pF", "threshold": "2.5 V"},
      "output": {
        "kind": "push_pull", "transition": "smoothstep",
        "rise": "5 ns", "fall": "4 ns",
        "pull_up": {"interpolation": "pchip", "units": ["V", "mA"],
                    "points": [[0, 0], [1, 6], [3, 10], [5, 11]],
                    "extrapolation": {"lower": "tangent", "upper": "tangent"}},
        "pull_down": {"interpolation": "pchip", "units": ["V", "mA"],
                      "points": [[0, 0], [1, 8], [3, 13], [5, 14]],
                      "extrapolation": {"lower": "tangent", "upper": "tangent"}}
      }
    }
  },
  "models": {
    "NAND2_demo": {
      "kind": "gate", "family": "CMOS_demo_5V",
      "pins": ["A", "B", "Y", "VCC", "GND"],
      "logic": {"op": "nand", "inputs": ["A", "B"], "output": "Y"},
      "delay": {"low_to_high": "6 ns", "high_to_low": "5 ns"}
    }
  }
}
~~~

Nach Aufnahme von `logic.yacs_lib` in `libraries` kann eine Schaltung folgende Instanz in `components` verwenden. Die übergeordnete Schaltung stellt die Versorgung `v5` und den Eingang `clk` bereit. Durch die Verbindung von B mit HIGH wirkt das NAND als Inverter.

~~~json
{
  "id": "U1A",
  "model": "NAND2_demo",
  "pins": {"A": "clk", "B": "v5", "Y": "out_n", "VCC": "v5", "GND": "0"}
}
~~~

Für ein komplettes 74xx-Gehäuse ordnet eine zusätzliche Zuordnung die Gatter den nummerierten Anschlüssen und gemeinsamen Versorgungen zu. Ein LS-Profil ergänzt unter anderem den Eingangsstrom, asymmetrische Ausgangskennlinien und eigene Schaltschwellen. Das funktionale NAND bleibt erhalten.

#### Prüfung vor dem Simulationsstart

Der Importer prüft Formatversion, Pflichtfelder, eindeutige Namen, Einheiten, Referenzen, vollständige Pinbelegungen und die in Abschnitt 3.3 beschriebenen Kennlinienbedingungen. Unbekannte Felder und doppelte Schlüssel werden gemeldet. Eine Fehlermeldung nennt Datei, Objektpfad, beanstandeten Wert und erwartete Größe. Beispielsweise verweist eine doppelte Stützspannung direkt auf `analog.yacs_lib → models.D_demo.current.points[3][0]`. Eine nicht unterstützte Versorgungsspannung darf nicht stillschweigend mit einem Profil für 5 V simuliert werden.

### 3.6 Digitale ICs aus Datenblättern beschreiben

Die Modellierung beginnt bei der Funktionstabelle im Datenblatt. Einfache Gatter brauchen nur einen Ausdruck oder eine Tabelle. Für Speicher und Zähler kommt ein Zustand hinzu. Größere ICs setzen sich aus mehreren Blöcken zusammen. Die folgenden TOML-Beispiele sind Bibliothekseinträge. Sie können gemeinsam geladen werden. Die elektrischen und zeitlichen Parameter kommen erst bei der Zuordnung zu einem konkreten Bauteil hinzu.

| Beschreibung | Geeignet für | Ausführung |
|---|---|---|
| Boolescher Ausdruck | Gatter, Multiplexer, Addierer | Vorberechnete Tabelle oder Folge typisierter Operationen |
| Wahrheitstabelle | Decoder, Freigaben, Tristate-Treiber | Direkte Zuordnung von Eingängen zu Ausgängen |
| Zustandsübergangstabelle | Latches, Flipflops, kleine Zustandsautomaten | Auswertung von Flanken, aktuellem Eingang und gespeichertem Zustand |
| Parametrierbarer Rust-Block | Zähler, Register, Schieberegister, Speicher | Eine Implementierung für verschiedene Breiten und Steuerfunktionen |
| Hierarchische Verschaltung | ICs aus mehreren Registern, Gattern oder Bustreibern | Verdrahtung geprüfter Blöcke mit getrennten Zuständen je Instanz |

#### Gatter als Ausdruck oder Wahrheitstabelle

~~~toml
schema_version = 1

[functions.NAND2]
kind = "expression"
inputs = ["A", "B"]
outputs = ["Y"]
assign = { Y = "!(A & B)" }

[functions.NAND2_table]
kind = "truth_table"
inputs = ["A", "B"]
outputs = ["Y"]
rows = [
  "0 - | 1",
  "1 0 | 1",
  "1 1 | 0"
]

[functions.TRI]
kind = "truth_table"
inputs = ["A", "OE_N"]
outputs = ["Y"]
rows = [
  "- 1 | Z",
  "0 0 | 0",
  "1 0 | 1"
]
~~~

Links vom Trennzeichen stehen die Werte in der Reihenfolge von `inputs`, rechts die Ergebnisse in der Reihenfolge von `outputs`. Ein Bindestrich bedeutet, dass die betreffende Stelle für diese Zeile beliebig ist. Das Kurzformat `"op": "nand"` aus Abschnitt 3.5 wird intern auf dieselbe Funktion abgebildet. Ein Modell gibt seine Logik genau einmal an.

Der Ausdrucksumfang beginnt mit Negation (`!`), UND (`&`), ODER (`|`), XOR (`^`), Klammern und Auswahl (`S ? B : A`). Für Busse kommen Vergleich, Addition, Subtraktion, Verschiebungen und Bitbereiche wie `Q[7:4]` hinzu. Ein Bus hat eine feste Breite, Bit 0 ist das niederwertigste Bit. Der Compiler meldet unzulässige Breitenwechsel. Ausdrücke sind frei von Seiteneffekten und enthalten weder Schleifen noch beliebigen Programmcode.

**Unbekannte Werte und Treiber.** Ein hochohmiger Treiber (`Z`) überlässt das Netz anderen Treibern. Zwei gegensätzlich aktive digitale Treiber ergeben `X` und eine Konfliktdiagnose. Ist der Konfliktstrom relevant, wird das Netz mit elektrischen Pinmodellen simuliert. Ein ungetriebener Eingang ohne definierten Ruhepegel gilt bei der Logikauswertung als unbekannt. Für kleine Tabellen werden alle mit dem Eingang vereinbaren binären Belegungen verglichen. Ein übereinstimmendes Ergebnis bleibt erhalten. So ergibt `NAND(0, X)` den Wert `1`, während `NAND(1, X)` unbekannt bleibt.

#### D-Flipflop mit asynchronem Preset und Clear

~~~toml
schema_version = 1

[functions.DFF74]
kind = "state_table"
inputs = ["PRE_N", "CLR_N", "CLK", "D"]
outputs = ["Q", "QN"]
initial = ["X", "X"]
default = "hold"
rows = [
  # PRE_N CLR_N CLK D | Q QN
  "0 1 - - | 1 0",
  "1 0 - - | 0 1",
  "0 0 - - | 1 1",
  "1 1 R 0 | 0 1",
  "1 1 R 1 | 1 0"
]
simultaneous_release = { pins = ["PRE_N", "CLR_N"], result = ["X", "X"] }
~~~

`R` bezeichnet einen sicheren Übergang von 0 nach 1, `F` die Gegenrichtung. `hold` erhält den Zustand, wenn keine Regel greift. Bei einer mehrdeutigen Flanke werden die möglichen Folgezustände verglichen. Bei gleichzeitig aktivem Preset und Clear stehen beim 74HC74 beide Ausgänge auf HIGH. Die gleichzeitige Freigabe behandeln wir konservativ mit `X` und einer Diagnose. Damit behauptet das Modell keinen bestimmten Ausgang eines physikalisch unbestimmten Vorgangs.

#### Zähler als parametrierbarer Funktionsblock

~~~toml
schema_version = 1

[functions.COUNT161]
kind = "counter"
bits = 4
modulus = 16
direction = "up"
clock = "CLK"
edge = "rising"
reset = { when = "!CLR_N", mode = "asynchronous", value = 0 }
load = { when = "!LOAD_N", mode = "synchronous", data = "D[3:0]" }
enable = "ENP & ENT"
output = "Q[3:0]"
carry = { pin = "RCO", expression = "ENT & (Q == 15)" }
~~~

Der Reset des 74HC161 wirkt sofort. Sonst übernimmt der Zähler an der steigenden Taktflanke zuerst einen aktiven Ladeauftrag, zählt bei Freigabe aufwärts oder hält den Wert. Der Übertrag wird kombinatorisch ausgewertet, auch wenn sich nur `ENT` ändert. Für die Zählfunktion des 74HC163 wird der Reset synchron ausgewertet. Für BCD-Varianten sind zusätzlich das Übertragskriterium und der Umgang mit ungültigen Zählerständen zu spezifizieren.

#### Zusammengesetztes Modell am Beispiel des 74HC595

~~~toml
schema_version = 1

[functions.SHIFT595]
kind = "composite"
inputs = ["SER", "SRCLK", "SRCLR_N", "RCLK", "OE_N"]
outputs = ["Q[7:0]", "Q7S"]

[functions.SHIFT595.blocks.shift]
kind = "shift_register"
bits = 8
clock = "SRCLK"
edge = "rising"
serial_in = "SER"
insert_at = 0
reset = { when = "!SRCLR_N", mode = "asynchronous", value = 0 }

[functions.SHIFT595.blocks.storage]
kind = "register"
bits = 8
clock = "RCLK"
edge = "rising"
data = "shift.Q[7:0]"

[functions.SHIFT595.blocks.driver]
kind = "tristate"
bits = 8
enable = "!OE_N"
data = "storage.Q[7:0]"

[functions.SHIFT595.connections]
"Q[7:0]" = "driver.Y[7:0]"
Q7S = "shift.Q[7]"
~~~

Der serielle Eingang wird in Bit 0 eingeschoben. Die übrigen Bits wandern zum nächsthöheren Index. `SRCLR_N` löscht nur das Schieberegister. `RCLK` übernimmt dessen Inhalt in das Ausgangsregister. `OE_N` schaltet ausschließlich die parallelen Treiber hochohmig. Die serielle Verbindung zum nächsten IC bleibt aktiv. Bei gemeinsamen steigenden Taktflanken übernimmt das Ausgangsregister den **vorherigen** Schieberegisterinhalt.

### 3.7 Bauteilbibliothek und Modellcompiler

#### Vom Funktionsblock zum fertigen IC

Das folgende Beispiel bindet vier NAND-Gatter an ein Gehäuse. Die Reihenfolge jedes Tripels ist `A, B, Y`. Die Verweise auf elektrische Profile und Zeitdatensätze setzen entsprechende Einträge in der Bibliothek voraus.

~~~toml
schema_version = 1

[packages.QUAD_NAND_DIP14]
pins = 14
power = { VCC = 14, GND = 7 }
function = "NAND2"
pin_order = ["A", "B", "Y"]
units = [[1, 2, 3], [4, 5, 6], [9, 10, 8], [12, 13, 11]]

[models."74LS00"]
kind = "device"
package = "QUAD_NAND_DIP14"
family = "74LS"
timing = "74LS00"

[models."74HC00"]
kind = "device"
package = "QUAD_NAND_DIP14"
family = "74HC"
timing = "74HC00"
~~~

**Zeitmodelle.** Ein Datensatz beschreibt den Pfad vom auslösenden Pin zum Ausgang. Er trennt steigende und fallende Verzögerung, Ein- und Ausschalten eines Tristate-Treibers sowie Setup-, Hold- und Mindestimpulszeiten. Jede Angabe enthält Messbedingungen und Quelle. Die Modellprüfung vergleicht die gesamte Verzögerung einschließlich der elektrischen Flanke unter der angegebenen Last. Verletzte Zeitbedingungen werden mit Instanz und Zeitpunkt gemeldet. Für einen nicht mehr eindeutig bestimmten Speicherwert liefert das Modell `X`.

**Vorgeschlagene Ablage.** Eine Modellbibliothek kann aus mehreren Dateien bestehen. Die Schaltung lädt die benötigten Dateien über `libraries`. Namen werden je Kategorie eindeutig aufgelöst, unabhängig von der Ladereihenfolge.

~~~text
models/
  functions/        gates.yacs_lib_toml, flipflops.yacs_lib_toml, counters.yacs_lib_toml, shift595.yacs_lib_toml
  characteristics/  ls_input.yacs_lib, ls_pullup.yacs_lib, ls_pulldown.yacs_lib
  families/         74ls.yacs_lib_toml, 74hc.yacs_lib_toml
  packages/         quad_nand_dip14.yacs_lib_toml
  timing/           74ls00.yacs_lib_toml, 74hc00.yacs_lib_toml
  devices/          74ls00.yacs_lib_toml, 74hc00.yacs_lib_toml
  tests/            nand_vectors.json, shift595_sequences.json
~~~

#### Übersetzung vor dem Simulationsstart

1. **Einlesen.** Beide Dateiformate in dieselbe interne Darstellung überführen. Quelldatei und Objektpfad für spätere Meldungen erhalten.
2. **Prüfen.** Namen, Bitbreiten, Richtung und Anzahl der Pins, Stromversorgung, Zeitangaben und elektrische Profile abgleichen. Rekursive Blockdefinitionen ablehnen. Tatsächliche Rückkopplungen in der Schaltung separat prüfen.
3. **Tabellen analysieren.** Für Kombinationstabellen jede binäre Belegung abdecken. Widersprüchliche Zeilen mit einer konkreten Gegenbelegung melden. Zustandstabellen dürfen eine explizite Halteregel verwenden. Flanken- und Resetprioritäten müssen eindeutig sein.
4. **Übersetzen.** Kleine Funktionen erhalten vorberechnete Ergebnistabellen. Bei vier Logikwerten und $n$ Eingängen entstehen bis zu $4^n$ Einträge. Oberhalb eines Speicherbudgets verwendet der Compiler kompakte Operationen oder parametrierte Rust-Blöcke. Text wird nur beim Laden ausgewertet.
5. **Instanziieren.** Unveränderliche Funktionen und Kennlinien teilen. Jedes Gatter erhält eigene Speicherwerte, Pinzustände und vorgemerkte Ereignisse. Eine Liste der abhängigen Blöcke begrenzt die Arbeit bei einer Flanke.
6. **Prüflauf.** Die Bibliotheksprüfung erzeugt Eingabekombinationen und Taktfolgen. Erwartete Ergebnisse stammen aus separat erfassten Datenblattfällen. Damit kann ein Fehler in der Modellbeschreibung auffallen, selbst wenn der Compiler sie korrekt übersetzt.

#### Neue Modelle aus Datenblättern anlegen

Für ein weiteres IC wird zuerst eine vorhandene Funktion gesucht. Anschließend werden Pinbelegung, Zeitpfade und Familienprofil zugeordnet. Abweichungen einzelner Pins erhalten eigene Parameter. Abschließend werden die Datenblattfälle und mindestens ein elektrischer Lastfall geprüft. Nur bei einer bisher fehlenden Grundfunktion ist ein neuer Rust-Block erforderlich.

Als spätere Eingabehilfe können Datenblatttabellen aus PDF-Dateien automatisiert oder KI-gestützt in Entwürfe übertragen werden. Jede Angabe bleibt auf Dokument, Revision und Fundstelle zurückführbar. Unklare Einheiten und fehlende Werte bleiben offen. Erst nach fachlicher Prüfung und bestandenen Tests wird ein Entwurf Teil der geprüften Bibliothek. Für die Struktur der Zeitpfade dient Liberty als Vorbild, für elektrische Pinmodelle IBIS. Beide bleiben von der Ausführung der Logik unabhängig.

## 4. Numerik und gemeinsame Simulationszeit

### 4.1 Wodurch die Simulation robust werden soll

Bei einer scheinbar endlosen Simulation unterscheiden wir vier Ursachen. Sie erfordern unterschiedliche Gegenmaßnahmen.

| Symptom | Erste Prüfung | Vorgesehene Gegenmaßnahme |
|---|---|---|
| Kein gültiger Startzustand | Bezugspotential, Quellenkonflikte, Anfangsladungen und Rückkopplungen | Topologie korrigieren oder einen konsistenten Startzustand berechnen |
| Viele Newton-Iterationen pro Schritt | Größtes Residuum, extreme Leitwerte, fehlerhafte Ableitungen | Gleichungen skalieren, Pivotisierung, gedämpfte Korrektur und kontrollierte Kennlinien |
| Newton konvergiert, aber der Zeitfehler bleibt groß | Schnelle Flanke, steife Dynamik oder schlecht aufgelöster Puls | Schrittweite anpassen, Ereigniszeit eingrenzen und geeignetes Integrationsverfahren wählen |
| Viele gültige Schritte oder Ereignisse bei kaum Zeitfortschritt | Wiederkehrende Schaltzustände, dicht liegende Zeitgrenzen, sehr kleine Zeitkonstanten | Ursache und beteiligte Netze melden, digitale Schleifen erkennen und Aufwand begrenzen |

Die drei Prüfungen **lösbare Gleichungen, hinreichend genaue Zeitintegration und richtige Ereignisfolge** müssen unabhängig voneinander bestehen. Insbesondere löst ein kleinerer Zeitschritt keinen Widerspruch zwischen zwei idealen Spannungsquellen.

### 4.2 Arbeitspunkt und implizites Euler-Verfahren

Die modifizierte Knotenanalyse (MNA) verwendet Knotenspannungen und ausgewählte Zweigströme als Unbekannte. Vor der Transientenanalyse berechnet der Solver einen konsistenten Anfangszustand. Bei mehreren möglichen Arbeitspunkten, beispielsweise in rückgekoppelten Schaltungen, kann der Anwender Anfangsladungen, Startwerte oder eine Versorgungsrampe vorgeben. Die Diagnose hält fest, welche Startbedingungen wirksam waren.

Im stationären Arbeitspunkt sind die zeitlichen Ableitungen null. Ein idealer Kondensator trägt dann keinen Strom bei. Scheitert Newton trotz gültiger Topologie, kann eine spätere Erweiterung die unabhängigen Quellen in mehreren Hilfsrechnungen bis zum Sollwert erhöhen. Diese Fortsetzung dient allein der Arbeitspunktsuche. Erst wenn die unveränderte Zielschaltung ihr Residuenkriterium erfüllt, darf die Transientenanalyse starten. Eine reale Einschaltflanke gehört dagegen als zeitabhängige Quelle in die Netzliste.

Als erstes Verfahren dient der implizite Euler-Schritt (Backward Euler). Für die Strombilanz an einem Knoten ergibt sich mit Schrittweite $h$ und dem letzten akzeptierten Zustand $x_n$ das Residuum

$$
F(x) = I(x,t_{n+1}) + \frac{Q(x)-Q(x_n)}{h} - b(t_{n+1}).
$$

Hier enthält $b$ die eingespeisten Quellenströme. Die zugehörigen Ableitungen der Bauteile gehen als $I'(x)+Q'(x)/h$ in die Jacobi-Matrix ein. Spannungsquellen und interne Zustände ergänzen das System um eigene Gleichungen.

Für einen linearen Kondensator wird die Umsetzung besonders einfach.

$$
i_{C,n+1}=\frac{C}{h}(u_{n+1}-u_n)
         =\underbrace{\frac{C}{h}}_{G_{\mathrm{eq}}}u_{n+1}
          -\frac{C}{h}u_n.
$$

Der erste Term liefert einen Leitwert, der zweite einen bekannten Beitrag aus dem letzten akzeptierten Zustand. Bei einer Änderung von $h$ müssen beide neu berechnet werden. Bei nichtlinearer Kapazität gehen die tatsächliche Ladungsdifferenz und die Ableitung $Q'(u_{n+1})/h$ in die Rechnung ein.

### 4.3 Auswahl des Integrationsverfahrens

Ein System mit sehr schnellen und sehr langsamen Abklingvorgängen kann steif sein. Für die lineare Testgleichung $\dot y=\lambda y$ mit negativem Realteil von $\lambda$ bedeutet **A-Stabilität**, dass die numerische Lösung für beliebige positive Schrittweiten nicht anwächst. **L-Stabilität** verlangt zusätzlich, dass sehr schnell abklingende Anteile bei großen Schritten gegen null gedämpft werden. Diese Eigenschaften gelten für die lineare Stabilitätsanalyse. Sie garantieren weder kleine Zeitfehler noch Newton-Konvergenz für eine konkrete Schaltung.

| Verfahren | Ordnung | Verhalten und Aufwand | Entscheidung |
|---|---:|---|---|
| Expliziter Euler | 1 | Bei schnellen Vorgängen stark begrenzte Schrittweite. Algebraische Zwangsbedingungen brauchen eine gesonderte Behandlung | Nur didaktischer Vergleich am RC-Glied |
| Impliziter Euler (Backward Euler, BDF1) | 1 | L-stabil, ein implizites Gleichungssystem je Teilschritt. Dämpft auch reale Schwingungen | Standard ab M1, Start und Neustart nach Sprüngen |
| Trapezregel | 2 | A-stabil, geringe künstliche Dämpfung. Bei steifen Anteilen können alternierende Fehler lange erhalten bleiben | Vergleich für lineare Schwingkreise und zur Erkennung übermäßiger Dämpfung |
| BDF2 (Gear zweiter Ordnung) | 2 | Bei konstanter Schrittweite A-stabil. Nutzt zwei vorherige Zustände und dämpft schnelle Anteile | Ab M6 für glatte Zeitabschnitte erproben |
| TR-BDF2 | 2 | L-stabile zweistufige Variante mit $\gamma=2-\sqrt{2}$. Benötigt zwei implizite Stufen pro Schritt | Spätere Option bei häufigen Neustarts und hohen Genauigkeitsanforderungen |

#### Rechenbeispiel für einen zu großen Zeitschritt

Ein zunächst auf 1 V geladener Kondensator entlädt sich über einen Widerstand. Für $z=h/(RC)$ gilt $u_{n+1}=g(z)u_n$. Wir wählen absichtlich einen Schritt von zehn Zeitkonstanten.

| Lösung | Faktor $g(z)$ | Spannung nach einem Schritt mit $z=10$ |
|---|---|---:|
| Exakt | $e^{-z}$ | 45,4 µV |
| Expliziter Euler | $1-z$ | −9 V |
| Impliziter Euler | $1/(1+z)$ | 90,9 mV |
| Trapezregel | $(1-z/2)/(1+z/2)$ | −666,7 mV |

Beim impliziten Euler bleibt die Spannung positiv und fällt monoton, liegt aber weit über dem exakten Wert. Die Trapezregel wechselt in jedem weiteren gleich großen Schritt das Vorzeichen. In einer gemischten Schaltung könnte dieses künstliche Schwingen zusätzliche Komparatorereignisse auslösen. Deshalb prüfen wir die zeitliche Genauigkeit auch nach erfolgreicher Lösung des Gleichungssystems.

#### Wechsel der Methode und Historie

Für BDF2 mit **konstanter** Schrittweite lautet der Ladungsanteil

$$
\left.\frac{dQ}{dt}\right|_{n+1}\approx
\frac{3Q_{n+1}-4Q_n+Q_{n-1}}{2h}.
$$

Bei variabler Schrittweite werden die Koeffizienten aus den tatsächlichen Zeitabständen berechnet und schnelle Schrittvergrößerungen begrenzt. Die erste BDF2-Implementierung wird zunächst bei konstantem $h$ geprüft. Nach einer Diskontinuität starten wir mit implizitem Euler neu, bis wieder genügend gültige Punkte auf derselben Seite des Ereignisses vorliegen. Verworfene Schritte ändern die Historie nie. Ein Methodenwechsel wird mit Zeitpunkt und Grund protokolliert.

### 4.4 Newton-Konvergenz und adaptive Zeitschritte

**Innere Schleife für das Gleichungssystem.** Das gedämpfte Newton-Verfahren löst $J\,\Delta x=-F$. Ausgangspunkt ist der letzte akzeptierte Zustand oder eine daraus berechnete Vorhersage. Zeilen und Unbekannte werden nach ihren Größenordnungen skaliert. Pivotisierung und eine Prüfung des linearen Residuums sollen schlecht gelöste Matrixsysteme erkennbar machen.

Die erste Korrektur versucht $x_{\mathrm{neu}}=x+\alpha\Delta x$ mit $\alpha=1$. Bei unzulässigen Modellwerten oder unzureichender Abnahme des skalierten Residuums wird $\alpha$ in einer begrenzten Suche halbiert. Bei starken Diodenkennlinien kann bereits vorab die Änderung der Zweigspannung begrenzt werden. Der Solver prüft die ursprüngliche Gleichung am neuen Punkt. Eine durch starke Dämpfung winzige Korrektur allein gilt nicht als Konvergenz.

**Äußere Schleife für den Zeitfehler.** Im Euler-Prototyp vergleichen wir einen vollen Schritt mit zwei halben Schritten bis zum selben Zeitpunkt. Beide Versuche beginnen im selben akzeptierten Zustand und verwenden dieselben Quellen und Ereignisgrenzen. Aus den Lösungen $x^{\mathrm{voll}}$ und $x^{\mathrm{fein}}$ entsteht für die überwachten Größen der normierte Fehler

$$
E=\max_j\frac{\lvert x_j^{\mathrm{fein}}-x_j^{\mathrm{voll}}\rvert}
{\mathrm{atol}_j+\mathrm{rtol}\max(\lvert x_j^{\mathrm{fein}}\rvert,\lvert x_j^{\mathrm{voll}}\rvert)}.
$$

Die absoluten Toleranzen tragen die jeweilige Einheit, etwa Volt für Spannungen und Ampere für Ströme. Die relative Toleranz ist dimensionslos. Das Newton-Verfahren prüft Änderungen und Gleichungsresiduen separat mit passenden Einheiten. Seine Fehlergrenzen sollen eng genug sein, damit die Iterationsfehler die Schätzung des Zeitfehlers nicht dominieren.

Für $E\leq1$ übernehmen wir die feinere Lösung, sofern auch alle Ereignisprüfungen erfolgreich waren. Bei $E>1$ wird der Schritt verworfen. Für glatte Abschnitte ist als Startwert für die Euler-Steuerung $h_{\mathrm{neu}}=h\cdot\mathrm{clip}(0{,}9/\sqrt{E},\,0{,}2,\,2)$ vorgesehen. Die Funktion begrenzt den Faktor auf das Intervall von 0,2 bis 2. Bei $E=0$ gilt der maximale Wachstumsfaktor. Die Werte sind zu testende Entwurfsparameter. Bei Newton-Abbruch fehlt eine gültige Fehlerschätzung, daher wird der Schritt separat verkleinert.

### 4.5 Ablauf eines gemischten Zeitschritts

1. Alle fälligen Digitalereignisse am aktuellen Zeitpunkt verarbeiten. Gleichzeitige Treiberänderungen gemeinsam auflösen. Folgewirkungen ohne Verzögerung in begrenzten weiteren Runden auswerten.
2. Den Zeitpunkt des nächsten bekannten Ereignisses, Quellenknicks oder Flankenendes als obere Grenze für den analogen Schritt verwenden.
3. Vom letzten akzeptierten Zustand aus einen Versuch rechnen. Newton-Iterationen verändern weder die gültige Historie noch die endgültige Ereigniswarteschlange.
4. Bei einer Schwellenüberquerung den frühesten Übergang zeitlich eingrenzen und bis dorthin neu rechnen. Für schnelle Pulse zusätzliche Zwischenwerte oder modellabhängige Schrittgrenzen verwenden. Gleiche Vorzeichen an beiden Schrittenden schließen einen kurzen Puls nicht aus.
5. Bei zu großem Fehler oder fehlender Konvergenz alle Versuchsdaten verwerfen und den Schritt verkleinern. Bei Erfolg die Zeit, Ladungen, internen Zustände und neuen Ereignisse gemeinsam übernehmen.
6. Messwerte ausschließlich aus akzeptierten Zuständen ausgeben. Die nächste Schrittweite aus Fehlerschätzung und bevorstehenden Ereignissen bestimmen.

Die digitale Simulation beginnt mit `0`, `1`, `X` und `Z`. Uninitialisierte Speicher starten mit `X`, soweit kein Startwert vorgegeben ist. Ereignisse erhalten eine deterministische Reihenfolge. Die erste Version verwendet für Gatter eine dokumentierte Trägheitsverzögerung, bei der ein zu kurzer Eingangsimpuls eine vorgemerkte Umschaltung aufheben kann.

**Gleichzeitige Taktflanken.** In jeder Ereignisrunde lesen alle getakteten Blöcke denselben Zustand vor der Flanke. Sie berechnen zunächst ihre Folgezustände und übernehmen diese anschließend gemeinsam. Die Ausgänge werden entsprechend ihren Pfadverzögerungen aktualisiert. Eine Änderung ohne Verzögerung löst bei Bedarf eine weitere Runde am selben Zeitpunkt aus. Diese Trennung verhindert, dass die Reihenfolge der Bauteile in der Netzliste das Ergebnis eines Schieberegisters bestimmt.

### 4.6 Abbruch und Diagnose

Jeder Lauf hat einstellbare Grenzen für Newton-Iterationen, Wiederholungen pro Schritt, minimale Schrittweite, Ereignisrunden ohne Zeitfortschritt und Gesamtrechenaufwand. Ein zusätzlicher Fortschrittswächter erkennt auch eine lange Folge akzeptierter, extrem kleiner Schritte. Ein manueller Abbruch muss zwischen Rechenschritten möglich sein.

| Beobachtung | Reaktion |
|---|---|
| Singuläres Gleichungssystem | Betroffene Gleichung auf Netz oder Quelle zurückführen und mögliche fehlende Bezugspfade nennen |
| Newton stagniert | Dämpfung versuchen, anschließend Schritt reduzieren und die größten skalierten Residuen protokollieren |
| Zeitfehler zu groß | Schritt wiederholen und die fehlerbestimmende Zustandsgröße melden |
| Digitale Schleife ohne Zeitfortschritt | Wiederkehrende Zustände und beteiligte Gatter ausgeben |
| Ungültige Zahl oder erschöpftes Budget | Lauf beenden und den letzten gültigen Zustand samt Statistik zugänglich machen |

Eine Diagnose unterscheidet beobachtete Fehler von vermuteten Ursachen. Hilfsleitwerte, veränderte Toleranzen oder künstliche Verzögerungen dürfen die Schaltung nicht unbemerkt verändern.

### 4.7 Ausgabe während und nach der Simulation

Der Auftrag wählt über `output.analog` und `output.digital` die Kanäle. Akzeptierte analoge Werte werden adaptiv, gleichmäßig oder fehlerbegrenzt komprimiert in `analog.csv` geschrieben. Digitale Änderungen stehen mit Zeit und Ereignisrunde in `digital.csv`. Das Ausgaberaster verändert die adaptive Schrittsteuerung nicht. Interpolation über Sprünge ist ausgeschlossen.

`metadata.json` kennzeichnet laufende, erfolgreiche, fehlgeschlagene und abgebrochene Läufe. Der Schreiber leert seine Puffer regelmäßig. `statistics.json`, `diagnostics.json` und `simulation.log` dokumentieren den Verlauf. Ein kontrollierter Abbruch bewahrt das letzte gültige Ergebnis. Die [Ausgabespezifikation](OUTPUT_FORMAT.md) legt die Einzelheiten fest.

## 5. Implementierungsplan und Meilensteine

Die Reihenfolge priorisiert die größten technischen Risiken. Die Abnahmekriterien sind anfängliche Entwicklungsziele. Aufwand und Termine lassen sich nach den ersten Messungen belastbarer abschätzen.

| Meilenstein | Umsetzung | Abnahme |
|---|---|---|
| **M0 – Reproduzierbare Basis** | Cargo-Workspace, Bibliothek, CLI, drei Formatspezifikationen, versionierte Schemas, Beispieltests, Bibliotheksverweise und Ergebnisdateien für einen Testlauf | Die CLI prüft einen Auftrag und startet einen Testfall. Ungültige Einheiten, unbekannte Modelle und falsche Pins liefern Fehler mit Objektpfad. Die Formattests bestehen. |
| **M1 – Lineare Transienten** | MNA, pivotierter Referenzsolver, R, C, Strom- und Spannungsquellen, Backward Euler, Schrittverdopplung, adaptive und gleichmäßige CSV-Ausgabe | Spannungsteiler und RC-Ladung bestehen die Referenztests. Eine schwebende Teilschaltung endet mit Diagnose. Das Ausgaberaster verändert die akzeptierten Schritte nicht. |
| **M2 – Nichtlineare Kennlinien** | PCHIP, Ableitungen, Extrapolation, gedämpftes Newton-Verfahren, Diode und Ladungsmodell | Beide Diodentests bestehen. Ein Gleichrichter mit Siebkondensator erreicht die Endzeit. Erzwungene Fehler lassen den letzten gültigen Zustand unverändert. |
| **M3 – Digitaler Modellcompiler und Ereignisse** | TOML und JSON für Bibliotheken, boolesche Ausdrücke, Wahrheitstabellen, Zustandsregeln, vierwertige Logik, Treiberauflösung, D-Flipflop, Zähler und Verzögerungen | NAND-Varianten stimmen überein. Tabellenfehler werden erkannt. Flanken, Reset-Priorität, kurze Pulse und Zählerfolge bestehen die Tests. Eine Schleife ohne Zeitfortschritt wird begrenzt. |
| **M4 – Elektrische Kopplung** | LS- und HC-Profile, Pin- und Zeitmodelle, Schwellenerkennung, Schmitt-Trigger und gemeinsames Zurücksetzen von Versuchsdaten | Eine NAND-Funktion treibt dieselbe Last mit zwei Profilen. RC-Schwellwert, Tristate, Open Collector und Schmitt-Oszillator bestehen die Tests. Ein verworfener Schritt erzeugt weder doppelte noch verlorene Flanken. |
| **M5 – Erster vollständiger Demonstrator** | Gehäuse und Pinzuordnung, gemeinsame Funktionsdefinitionen, 74LS00 und 74HC00, generischer BJT, LED, Komparator und TTL-Zähler mit RC-Reset | Alle vier NAND-Gatter je Gehäuse funktionieren unabhängig. Der Zähler startet reproduzierbar, zählt korrekt und treibt die Last plausibel. Ein weiteres kompatibles IC lässt sich allein aus Bibliotheksdaten ergänzen. |
| **M6 – Praxistest und Skalierung** | Dünnbesetzter Solver, generischer MOSFET, Operationsverstärker, BDF2-Vergleich, komprimierte Ausgabe und reale Problemschaltungen | Die Solver stimmen innerhalb der Toleranzen überein. Rekonstruierte Signale halten die Fehlergrenzen ein. Der Vergleichsbericht dokumentiert erfolgreiche und gescheiterte Läufe einschließlich ngspice. |
| **M7 – Zusammengesetzte ICs und Bibliotheksprüfung** | Hierarchische Verschaltung, Busausdrücke, Register, 74HC595, Zeitprüfungen, Bibliotheksprüfung und Erzeugung von Testvektoren | Schieben, Übernehmen, Löschen, Kaskadieren und Tristate stimmen mit unabhängigen Datenblattfällen überein. Gemeinsame Taktflanken sind reihenfolgeunabhängig. Fehlerhafte Blockverweise und widersprüchliche Pinbelegungen liefern eine Diagnose. |

**Abhängigkeiten.** Nach M0 kann M3 unabhängig von M1 und M2 entstehen. M4 verbindet beide Zweige. M5 ist die erste nutzbare Version für die angestrebte Schaltungsklasse. M6 und M7 bauen auf M5 auf und können unabhängig voneinander bearbeitet werden.

### K1 – KiCad-Import

K1 beginnt nach M0 mit der Eingabe über die CLI. Die linearen Referenztests setzen M1 voraus, der Gehäusetest die Pinzuordnung aus M5. Die GUI nutzt denselben Importer in G2.

Die folgenden Abnahmetests werden für KiCad 10 und KiCad 11 getrennt durchgeführt. Für jede Hauptversion verwenden wir einen darin gespeicherten Schaltplan und den zugehörigen Netzlistenexport. Das Prüfprotokoll nennt die genaue KiCad-Version und den verwendeten Importweg.

| Abnahmetest | Erwartetes Ergebnis |
|---|---|
| Spannungsteiler in KiCad | Der automatisch geöffnete Schaltplan und die separat exportierte XML-Netzliste ergeben dieselbe Pin-Netz-Zuordnung. Am Mittelpunkt liegen wie im [Referenzfall](examples/divider/simulation.yacs_sim) 2,5 V an. |
| Hierarchischer Schaltplan mit 74HC00 | Lokale Netze mit gleichem Namen bleiben getrennt. Vier Gatter und die Versorgung gehören zu einem Gehäuse. |
| Erneuter Import | Eine geänderte Widerstandsangabe wird übernommen. Ein entfernter Messknoten wird vor dem Start gemeldet. Schaltplan und gespeicherter Analyseauftrag bleiben unverändert. |

### LTspice und SPICE

Bei der [Übernahme von LTspice-Schaltplänen](INPUT_FORMAT.md#8-ltspice-import) haben robuste Zeitintegration und nachvollziehbare Modellannahmen Vorrang vor herstellerspezifischen Details. Der Import bewahrt die Verdrahtung, zeigt die Modellzuordnung an und meldet nicht unterstützte elektrische Angaben. Die Ergebnisansicht verwendet die gespeicherte Anordnung. Bei [reinen SPICE-Netzlisten](INPUT_FORMAT.md#7-spice-import) erzeugt YACS die Zeichnung automatisch.

### Meilensteine der Desktop-Oberfläche

Die G-Reihe kann unabhängig von der weiteren Solveroptimierung voranschreiten. G1 beginnt mit den vorhandenen Musterdateien. Für G2 und G3 sind jeweils die im Test verwendeten Kernfunktionen erforderlich.

| Meilenstein | Grundlage | Abnahmetest |
|---|---|---|
| **G1 – Signalansicht** | [Spannungsteiler](examples/divider/results/), [NAND](examples/digital/results/) und synthetische Messreihen | Die Cursor zeigen 2,5 V am Teiler und 1 ns Verzögerung zwischen der steigenden Flanke von `a` und der fallenden Flanke von `y`. Eine einzelne Spitze unter einer Million Stützstellen bleibt in der Gesamtansicht sichtbar. |
| **G2 – Simulationssteuerung** | G1, KiCad-Import über K1, analoge Läufe ab M1, Diagnose ab M2, gemischter Test ab M4 | Ein pausierter und fortgesetzter Lauf liefert dieselbe Ereignisfolge und dieselben Messwerte innerhalb der Toleranzen wie ein ununterbrochener Lauf. Bei erzwungenem Abbruch bleibt die letzte gültige Kurve sichtbar. Die Diagnose springt zum Fehlversuch. |
| **G3 – Modelleditor** | Modellprüfung und Spline-Auswertung aus M2, Bibliothekseinleser aus M3 | Die Beispiel-Diode zeigt Strom und Steigung. Eine doppelte Stützspannung wird mit Zeilenangabe abgelehnt. Nach Korrektur, Speichern und erneutem Laden stimmen Kennlinie und Ableitung überein. |

### G4 – Implementierungsplan für die Schaltplanansicht

| Schritt | Geplante Arbeit und Abnahme |
|---|---|
| 1. Schaltplanmodell | Geometrie, Symboldefinitionen, Blattinstanzen und Pinzuordnungen einlesen. Den Dateizugriff für KiCad 10 und neuer vom Modell trennen, damit später auch die IPC-Anbindung für KiCad 11 dasselbe Modell beliefern kann. |
| 2. Eigener Renderer | Symbole, Pins, Leitungen, Verbindungspunkte und Texte in KiCad-ähnlichen Farben zeichnen. Drehungen, Spiegelungen und Kreuzungen ohne Verbindung prüfen. Auch nach Zoom und Verschieben müssen sichtbare Anschlüsse und anklickbare Bereiche übereinstimmen. |
| 3. Navigation | Blattwechsel, Bauteilsuche und geteilte Ansicht umsetzen. Im [hierarchischen Beispiel](examples/kicad/hierarchy.kicad_sch) müssen die gleichnamigen lokalen Netze beider Blätter getrennt bleiben. |
| 4. Messungen | Messspitzen und Messliste synchronisieren. Am [Spannungsteiler](examples/kicad/divider.kicad_sch) müssen sich 2,5 V am Ausgang und 2,5 mA durch R1 in positiver Richtung auswählen lassen. Für Differenzspannungen zwei Netze in Messreihenfolge wählen. |
| 5. Ergebnisse | Momentanwerte und digitale Zustände im Schaltplan mit Zeitcursor und Wiedergabe synchronisieren. Fehlende Messwerte eindeutig kennzeichnen. |
| 6. Aktualisierung | Änderungen an Haupt- und Unterblättern erkennen. Beim Aktualisieren eindeutige Messpunkte und Modellzuordnungen erhalten und unklare Zuordnungen zur Prüfung anzeigen. |
| 7. KiCad 11 | Verfügbare IPC-Funktionen des Schaltplaneditors prüfen und die direkte Verbindung optional ergänzen. Der dateibasierte Ablauf bleibt unabhängig davon nutzbar. |

### Prüfwerte für die ersten Meilensteine

| Versuch | Referenz und vorgeschlagene Grenze |
|---|---|
| Spannungsteiler mit zweimal 1 kΩ an 5 V | 2,5 V am Mittelpunkt, absoluter Fehler höchstens 1 µV |
| RC-Ladung mit 1 kΩ, 1 µF und 5 V, anfangs ungeladen | Nach 1 ms etwa 3,1606 V, maximal 5 mV Abweichung an den Messpunkten von 0 bis 5 ms |
| Vierpunktdiode aus Abschnitt 3.3 bei 0,5 V über 1 kΩ | Arbeitspunkt bei 491,45 mV ± 0,01 mV, kein negativer differentieller Leitwert im Tabellenbereich |
| Diode aus Abschnitt 3.5 bei konstant 1 V über 1 kΩ | Separater Gleichstromtest nach dem Ende der Rampe mit 589,90 mV ± 0,01 mV als stationärem Grenzwert. Der Wert gilt nicht als Vorgabe für einen bestimmten transienten Zeitpunkt. |
| Spline-Auswertung | Exakte Stützwerte bis auf Rundungsfehler, gleiche links- und rechtsseitige erste Ableitung bei PCHIP, Prüfung der Randtangenten und der Steigung im Inneren |
| Entladung aus Abschnitt 4.3 | Ein erzwungener einzelner Euler-Schritt ohne Schrittverdopplung liefert 1/11 V. Bei aktiver Fehlerkontrolle und enger Toleranz muss der zu große Schritt verworfen werden. |
| Glatte RC-Entladung mit festen Schritten | Im asymptotischen Bereich sinkt der Fehler am gleichen Endzeitpunkt beim Halbieren von $h$ ungefähr um Faktor 2 bei implizitem Euler und Faktor 4 bei BDF2 mit geeignetem Startwert. |
| Idealer hochohmiger Schwellwertdetektor am selben RC-Glied | Bei 2,5 V genau eine steigende Flanke nach etwa 693,15 µs, Zeitfehler höchstens 2 µs |
| Wiederholung mit verworfenem Versuchsschritt | Identische digitale Ereignisfolge und analoge Ergebnisse innerhalb der Toleranzen gegenüber einem Lauf mit denselben akzeptierten Schritten |
| Fehlerfall mit kleinem Rechenbudget | Eindeutiger Abbruchgrund, letzter gültiger Zeitpunkt und betroffene Bauteile, soweit zuordenbar |

### Abnahmetests der digitalen Modellbibliothek

| Meilenstein und Test | Erwartetes Ergebnis |
|---|---|
| M3 · NAND als Ausdruck, Tabelle und eingebauter Operator | Alle 16 Kombinationen aus `0`, `1`, `X` und `Z` stimmen bei Eingängen ohne Ruhepegel überein. JSON und TOML ergeben dieselbe Funktion. |
| M3 · Fehlerhafte Wahrheitstabelle | Eine Lücke und ein Widerspruch ergeben jeweils eine Diagnose mit Zeilennummern oder fehlender Belegung. |
| M3 · 74HC74 | Asynchrones Setzen und Löschen haben Vorrang. Bei gleichzeitiger Freigabe aus dem verbotenen Zustand erscheinen `X` und eine Diagnose. |
| M3 · 74HC161 und 74HC163 | Ein Reset zwischen zwei Taktflanken wirkt beim 161 sofort. Beim 163 wirkt er erst an der steigenden Flanke, sofern er dann noch aktiv ist. Laden hat Vorrang vor Zählen. |
| M4 · Elektrische Last | Bei gleicher Logik und Last ergeben sich die Arbeitspunkte aus den jeweiligen LS- und HC-Kennlinien. Im Tristate bestimmt ein externer Pull-up den Pegel unter Berücksichtigung der Leckströme. |
| M5 · Vierfach-NAND | Alle 14 Pins sind korrekt zugeordnet. Ein Wechsel an Pin 1 wirkt bei HIGH an Pin 2 auf Pin 3. Die übrigen Ausgänge behalten bei stabiler Versorgung ihren Zustand. |
| M7 · 74HC595 mit gemeinsamem Takt | Nach Löschen des Schieberegisters und Einlesen einer Eins übernimmt das Ausgangsregister an der ersten gemeinsamen Flanke null, an der zweiten den Wert eins. Eine vertauschte Blockreihenfolge ändert nichts. |
| M7 · Timing und Freigabe | Ein absichtlich verletztes Setup-Fenster erzeugt eine Diagnose. Das Abschalten der Ausgänge ändert weder Registerinhalt noch seriellen Ausgang. |

**Optionale Erweiterung von M7.** Nach bestandener Bibliotheksprüfung wird die Eingabehilfe aus Abschnitt 3.7 an einem separat manuell erfassten Datenblatt erprobt. Die erzeugten Entwürfe müssen Quellen, Einheiten und offene Felder ausweisen. Ihre Logik, Zeitpfade und Pinzuordnung werden gegen die manuelle Referenz geprüft. Der Simulator bleibt ohne diese Eingabehilfe vollständig nutzbar.

### Zusätzliche Abnahme der Schnittstellen

- **M0** verwendet die sechs Schemas und die Beispieldateien als gemeinsame Grundlage. Der erste Commit mit den Spezifikationen dokumentiert die Vorbereitung. Der Abschlusscommit folgt erst nach Abnahme des ausführbaren M0.
- **M2** prüft bei erzwungenem Solverabbruch den letzten bestätigten Zeitpunkt und die Diagnose. Verworfene Versuche erzeugen keine Messzeilen.
- **M3** vergleicht die Ereignisse des [NAND-Beispiels](examples/digital/results/digital.csv) einschließlich Anfangszustand mit der Referenz.
- **M4** erfasst beim [CMOS-Inverter](examples/mixed/simulation.yacs_sim) den logischen Ausgang und die analoge Pinspannung getrennt.
- **M5 bis M7** ergänzen die Formate vor der Freigabe neuer Modellarten und prüfen bestehende Beispiele auf Kompatibilität.

### Entscheidung nach dem Praxistest

Für den Vergleich werden dieselben Anregungen, Lasten, Startbedingungen, Messpunkte und Endzeiten verwendet. Als Vergleich dienen ngspice mit klassischen Modellen und, sofern verfügbar, eine Variante mit XSPICE. Abweichende Modellannahmen werden dokumentiert. Ein schnellerer Lauf mit vereinfachter Logik belegt für sich genommen keine bessere Solverkonvergenz.

Pro Fall erfassen wir Endzeit, Laufzeit, akzeptierte und verworfene Schritte, Newton-Iterationen, kleinste Schrittweite, Signalfehler und Flankenzeiten. Wir wiederholen kritische Fälle mit engeren Toleranzen und kleinerer maximaler Schrittweite. Die bisherigen Problemschaltungen des Anwenders liegen noch nicht als Testfälle vor. Bis dahin bleibt die Aussage zur Robustheit auf die synthetischen Beispiele beschränkt.

Falls die Modelle die gewünschte Genauigkeit erreichen, der eigene Solver aber keinen messbaren Vorteil bringt, prüfen wir die Wiederverwendung der Modellbibliothek mit ngspice/XSPICE oder eine Anbindung an SUNDIALS IDA. Multirate-Verfahren, Parallelisierung und IBIS-Import folgen erst bei nachgewiesenem Bedarf.

## 6. Umsetzungsstand

- [x] M0 bis M2 mit Rust-Workspace, CLI, Formatprüfung, linearen und nichtlinearen Transienten.
- [x] M3 bis M5 mit Logikcompiler, elektrischen Profilen, Schmitt-Trigger, LED-Zähler und NAND-Gehäusen.
- [x] M6 mit dünnbesetzten Zeilen, BDF2, Kompression und synthetischen Lasttests.
- [x] M7 mit Registerblöcken, 74HC595, Zeitfenstern und kombinatorischen Testvektoren.
- [x] K1 für KiCad 10.0.3 mit Spannungsteiler und hierarchischem Schaltplan.
- [x] G1 bis G3 mit Signalansicht, Steuerung, Live-Diagnose und Modelleditor.
- [x] G4, Schritte 1 bis 6 mit eigenem Vektor-Renderer, interaktiver Messauswahl und synchroner Ergebnisanzeige für die KiCad-10-Beispiele.
- [ ] G4, Schritt 7 mit einem laufenden KiCad-11-Schaltplaneditor prüfen. Der optionale IPC-Zugriff ermittelt das gespeicherte Hauptblatt.
- [ ] K1 zusätzlich mit KiCad 11 und einem damit gespeicherten Schaltplan abnehmen.
- [ ] M6 mit den bisherigen Problemschaltungen und vergleichbaren ngspice-Modellen abnehmen.
- [ ] M7 gegen reale Datenblätter und gemessene elektrische Lastfälle abgleichen.

Die Häkchen beziehen sich auf die beschriebenen Funktionsumfänge. Bekannte Einschränkungen und die gesondert ausstehenden Praxistests stehen in [UMSETZUNG.md](UMSETZUNG.md).

## 7. Technische Referenzen

- [KiCad-CLI – Netzlistenexport](https://docs.kicad.org/10.0/en/cli/cli.html) für den automatischen Export im Format `kicadxml`
- [KiCad-Schaltplanformat](https://dev-docs.kicad.org/en/file-formats/sexpr-schematic/) als Grundlage für einen direkten Leser

- [SciPy – Interpolationsverfahren im Vergleich](https://docs.scipy.org/doc/scipy/reference/interpolate.html) für kubische Splines, Hermite-Interpolation, Akima und B-Splines
- [A. Donev – Stabilität und steife Differentialgleichungen](https://math.nyu.edu/inmemoriam/donev/Teaching/NMII/Lectures/Lecture-Stability.handout.pdf#page=22) für die Dämpfung schneller Vorgänge bei implizitem Euler, Trapezregel und TR-BDF2
- [Caltech – Zeitintegration mit TR-BDF2](https://users.cms.caltech.edu/~owhadi/index_htm_files/Owhadi-ICERM-June-PartIII.pdf#page=61) für die zweistufige Formulierung
- [PCHIP und seine Ableitungen](https://docs.scipy.org/doc/scipy/reference/generated/scipy.interpolate.PchipInterpolator.html) als unabhängige Referenz für die Rust-Implementierung
- [Ladungsbasiertes MOSFET-Modell](https://www.iue.tuwien.ac.at/pdf/ib_1996/CP1996_Schrom_1.pdf) für interpolierte Anschlussströme und Ladungen
- [IBIS Modeling Cookbook](https://ibis.org/cookbook/cookbook-v4.pdf) für elektrische Pinmodelle und Lastbedingungen
- Datenblätter von Texas Instruments für [SN74LS00](https://www.ti.com/lit/ds/symlink/sn74ls00.pdf) und [SN74HC00](https://www.ti.com/lit/ds/symlink/sn74hc00.pdf)
- [ngspice/XSPICE](https://ngspice.sourceforge.io/xspice.html) und [74xx-Modellbibliotheken](https://ngspice.sourceforge.io/modelparams.html) für Vergleichsläufe
- Datenblätter von Texas Instruments für [SN74HC74](https://www.ti.com/lit/ds/symlink/sn74hc74.pdf), [SN74HC161](https://www.ti.com/lit/ds/symlink/sn74hc161.pdf), [SN74HC163](https://www.ti.com/lit/ds/symlink/sn74hc163.pdf) und [SN74HC595](https://www.ti.com/lit/ds/symlink/sn74hc595.pdf) für unabhängige Funktions- und Timingtests
- [SUNDIALS IDA](https://sundials.readthedocs.io/en/latest/ida/Mathematics_link.html) für alternative DAE-Integration und Ereigniserkennung
