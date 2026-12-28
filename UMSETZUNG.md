# Umsetzung und Annahmen

Dieses Protokoll trennt die getesteten Funktionen von den Zielen im [Konzept](KONZEPT.md). Die Reihenfolge folgt den Abhängigkeiten. Teilstände sind ausdrücklich gekennzeichnet.

## M0 – Basis

- Rust 2024, Bibliothek und CLI im selben Cargo-Paket. Die CLI versteht `cargo run -- check examples/divider/simulation.json` und `cargo run -- run examples/divider/simulation.json --out results/erster-lauf`. Für jeden Lauf einen leeren oder neuen Ordner verwenden.
- Die Prüfung liest JSON und TOML mit eingebetteten Schemas, prüft Modell-, Pin- und Signalverweise. Der erste reale Lauf liefert am Spannungsteiler 2,5 V und 2,5 mA. Die Daten in `examples/*/results` bleiben unveränderte Sollwerte.
- KiCad 10.0.3 ist lokal vorhanden. KiCad 11 und ngspice sind nicht im Suchpfad. Vergleiche mit diesen Werkzeugen werden nur bei tatsächlicher Ausführung als geprüft gewertet.

## M1 – Lineare Transienten

Implizites Euler mit Schrittverdopplung, DC-, Puls- und PWL-Quellen. Der Referenzsolver skaliert Zeilen und pivotiert. Kondensatorströme sind eigene Unbekannte. Getestet werden die gesamte RC-Kurve, unveränderte Schrittzahl bei Rasterwechsel, schwebende Schaltung und Budgetabbruch.
