# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

feature/compact-random från 5471789 på master och origin/master. PR mot master för kompakt random() på feature/compact-random. Kontrollera aktuell status på GitHub. Early Access 1 publicerades från 04213bf.

## Verifiering

Signerad random() med 16807 i Rust och NASM. Äldre patchar med slump får ändrat ljud. Konstantvikning bevarar observerbart tecken på noll. 337 tester godkända med cargo test --release --locked --no-fail-fast -- --include-ignored, även Win32. cargo fmt --check och cargo clippy --locked --all-targets -- -D warnings godkända.

target/rng-before och target/rng-after byggdes med pwsh, AGM 1.0.2 och Crinkler 3.0b. song ASM 34065 → 33289 byte och EXE 2318 → 2210 byte. song2 ASM 38085 → 37309 byte och EXE 2518 → 2402 byte. Slutlig export hashverifierad mot uppmätta ASM-filer. Båda renderade med tests/support/render.asm med ändliga ljudvärden. Ingen högtalaruppspelning.

## Lokalt och nästa steg

Bevara ospårade demos/songs/song.asm och song.exe samt song2.json, song2.asm och song2.exe. De är oförändrade. Nästa steg är lyssningsjämförelse och PR-granskning. Windows PowerShell 5.1 kräver att skriptet startas via pwsh -File. Lokal Crinkler ligger i AGM:s build-katalog.
