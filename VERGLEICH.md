# Abnahme und Vergleich

Messung am 28. Dezember 2026 unter Windows mit dem optimierten lokalen Rust-Build. Die Testschaltungen sind synthetisch. Die bisherigen Problemschaltungen des Anwenders liegen noch nicht vor.

## Ergebnisse

**Alle 18 Läufe erreichten die Endzeit.** Bei den vier verfeinerten Rechnungen werden die maximale Schrittweite halbiert und die Toleranzen auf `rtol = 1e-5`, `atol_v = 0.1 uV` und `atol_i = 0.1 nA` gesetzt. Die acht Basisläufe verwenden gemeinsame Solverstandards. Auftragsspezifische Toleranzen werden dafür entfernt. Lasttests ergänzen Widerstandsketten mit Mittelpunktmessung und NAND-Ketten mit 1 ns pro Gatter. Die Mittelpunktspannung wird gegen 2,5 V geprüft, die Ausgangsflanke gegen 5 ns plus Kettenlänge in ns.

Die Laufzeit stammt aus `statistics.json` und umfasst den Simulationslauf ab Beginn der Ergebnisausgabe. RAM bezeichnet den maximalen Windows-Arbeitssatz des gesamten CLI-Prozesses einschließlich Eingabeprüfung. Die Werte sind Einzelmessungen. Die Spalte Wechsel zählt ausgegebene digitale Änderungen nach der Initialisierung. Bei gleichzeitigen Änderungen mehrerer Bits kann ein Zeitpunkt mehrfach vorkommen.

| Fall | Ende s | Lauf ms | RAM MiB | Schritte | verworfen | Newton | min. h s | Wechsel |
|---|---|---|---|---|---|---|---|---|
| counter | 1e-06 | 43.72 | 175.2 | 588 | 15 | 4747 | 9.931e-11 | 7 |
| counter-fein | 1e-06 | 65.95 | 175.7 | 1182 | 16 | 9168 | 2.078e-11 | 7 |
| digital | 1.5e-08 | 0.83 | 175.1 | 0 | 0 | 0 | – | 4 |
| diode-rc | 0.005 | 6.90 | 175.3 | 619 | 6 | 4186 | 2.913e-08 | 0 |
| diode-rc-fein | 0.005 | 13.99 | 174.9 | 1460 | 6 | 9986 | 1.745e-09 | 0 |
| divider | 0.002 | 2.28 | 112.2 | 7 | 0 | 0 | 2e-05 | 0 |
| mixed | 1.6e-07 | 76.96 | 175.2 | 4644 | 27 | 30736 | 6.572e-13 | 4 |
| mixed-fein | 1.6e-07 | 165.21 | 175.4 | 10334 | 26 | 67584 | 1.058e-12 | 4 |
| quad | 1e-07 | 2.54 | 175.4 | 29 | 2 | 181 | 5e-10 | 1 |
| rc | 0.005 | 3.65 | 112.3 | 478 | 3 | 0 | 8.792e-07 | 0 |
| rc-fein | 0.005 | 3.79 | 112.2 | 994 | 4 | 0 | 2.715e-07 | 0 |
| shift | 4e-08 | 1.23 | 175.2 | 0 | 0 | 0 | – | 11 |
| R16 | 3e-07 | 1.00 | 112.2 | 13 | 0 | 0 | 3e-09 | 0 |
| R64 | 3e-07 | 1.98 | 112.2 | 13 | 0 | 0 | 3e-09 | 0 |
| R256 | 3e-07 | 14.25 | 112.7 | 13 | 0 | 0 | 3e-09 | 0 |
| NAND16 | 3e-07 | 1.30 | 175.6 | 0 | 0 | 0 | – | 1 |
| NAND64 | 3e-07 | 3.74 | 175.4 | 0 | 0 | 0 | – | 1 |
| NAND256 | 3e-07 | 52.88 | 176.0 | 0 | 0 | 0 | – | 1 |

- counter, Flanken in ns bei 219.12, 419.12, 419.12, 619.12, 819.12, 819.12, 819.12. Maximale Verschiebung 0 ns.
- Diodenspannung am Ende 589.899546 mV, verfeinert 589.899546 mV.
- mixed, Flanken in ns bei 16, 49, 96, 129. Maximale Verschiebung 3.3087e-15 ns.
- RC Standard, maximale Abweichung von der Exponentialfunktion 4.076 mV.
- RC Fein, maximale Abweichung von der Exponentialfunktion 2.023 mV.

## Beobachtete Fehler und Anpassungen

- Bei der ersten Messung ergab `rtol = 1e-4` maximal 6,434 mV Fehler für die RC-Ladung. Das überschritt die Grenze von 5 mV. Die gemeinsame Vorgabe beträgt nun `4e-5`. Die strengere Einstellung erhöht den Rechenaufwand bei schnellen Flanken.
- Die 256 NAND-Stufen brachen im ersten Versuch bereits bei null mit `DELTA_LIMIT` an U255.Y ab. Die Initialisierung stabilisiert die Stufen ohne künstliche Taktflanken. Nach der letzten Stufe ist noch eine Runde zur Übernahme des Endwerts erforderlich. Das neue Limit beträgt 512. Echte Schleifen werden weiterhin begrenzt.
- Die Regressionstests erzwingen außerdem ein singuläres Gleichungssystem, eine Schleife ohne Zeitfortschritt, zu wenig Schritte und eine vernachlässigbare Zeitentwicklung. Diese Läufe sollen mit einem erklärten Fehler enden.
- Der gemischte Inverter erfordert bereits für 160 ns mehrere tausend Schritte. Die Suchkosten der Ereignisverwaltung steigen bei langen Ketten erkennbar. Für große Platinen und lange Laufzeiten fehlen noch belastbare Messungen.

## Vergleich mit ngspice 46

Der identische ungeladene RC-Zweig aus 1 kΩ und 1 µF wird bei 5 V für 5 ms simuliert. Die Referenz ist `5 · (1 − exp(−1000 t))` in Volt mit t in Sekunden. Das Vergleichsskript verwendet die unveränderte RC-Beispieldatei mit ihrer expliziten Toleranz. Deshalb unterscheidet sich dieser Wert vom Standardlauf in der Tabelle.

| Verfahren | Ausgabepunkte | Maximalfehler |
|---|---|---|
| YACS Backward Euler mit Schrittverdopplung | 501 gleichmäßig | 2,0832 mV |
| YACS BDF2 mit Euler-Start | 138 adaptiv | 0,20094 mV |
| ngspice 46, Transientenanalyse mit UIC | 114 adaptiv | 0,36061 mV |

Jedes Verfahren wird an seinen eigenen Ausgabezeitpunkten ausgewertet. Das ist eine Funktionsprüfung. Daraus lässt sich keine allgemeine Rangfolge für Geschwindigkeit, Stabilität oder Genauigkeit ableiten. Die DLL aus KiCad 10.0.3 meldete eine fehlende Initialisierungsdatei spinit. Die RC-Analyse lief vollständig durch. Der BDF2-Wert stammt aus dem separaten Rust-Test `compression_and_bdf`. Für die komplexen Schaltungen fehlen entsprechend kalibrierte Vergleichsmodelle.

## Belasteter Inverter mit ngspice und XSPICE

Alle drei Varianten laufen bis 160 ns mit derselben 5-V-Impulsquelle, 2 ns Anstiegs- und Abfallzeit, 4 pF am Wechselspannungseingang und 20 pF Ausgangslast. Die Tabelle zeigt die linear interpolierten Durchgänge der **analogen Ausgangsspannung** durch 2,5 V. Die internen YACS-Logikwechsel aus der oberen Tabelle gehen der elektrischen Ausgangsflanke voraus.

| Modell | 1. fallend | 1. steigend | 2. fallend | 2. steigend |
|---|---|---|---|---|
| YACS mit CMOS-Pinprofil | 21,847 ns | 56,540 ns | 101,847 ns | 136,540 ns |
| ngspice mit komplementären Level-1-MOSFETs | 16,070 ns | 49,320 ns | 96,069 ns | 129,320 ns |
| ngspice mit XSPICE | 20,436 ns | 54,089 ns | 100,478 ns | 134,089 ns |

YACS schaltet ein NAND mit zweitem Eingang auf HIGH und tabellierten Treiberströmen. Das MOS-Modell schaltet ohne separate Logiklaufzeit. XSPICE verwendet ADC-Brücke, Inverter, DAC-Brücke und 160 Ω Serienwiderstand. Logikverzögerungen und nominelle Flankendauern stimmen mit dem CMOS-Beispiel überein. Die XSPICE-Flanken passieren die Schwelle im ersten Zyklus etwa 1,41 bzw. 2,45 ns früher als bei YACS. Die Unterschiede hängen auch von den vereinfachten Treibern ab. Sie sind kein Maß für den numerischen Fehler. Alle Bauteilwerte wurden für den Funktionstest gewählt.

Die ersten Versuche konnten die Code-Modelle wegen der Leerzeichen im Installationspfad nicht laden. Das Vergleichsskript verwendet nun die Windows-Kurzpfade. Auf dem Testsystem ließen sich damit beide Module laden.

## Reproduktion in PowerShell

~~~powershell
cargo build --release --workspace --locked
python tools/benchmark.py target/release/yacs.exe
python tools/compare_rc.py target/release/yacs.exe "C:\Program Files\KiCad\10.0\bin\ngspice.dll"
python tools/compare_inverter.py target/release/yacs.exe "C:\Program Files\KiCad\10.0\bin\ngspice.dll" "C:\Program Files\KiCad\10.0\lib\ngspice"
cargo test --test acceptance -- --nocapture
~~~
