# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

PR #63 för kompakt random() mergades till master. PR #64 (2264350) mergades till 6929b6b. Publicerad v0.1.0-early-access.2 för Windows x64 pekar på 6929b6b. Bas för fas 10.1 är dbe10af efter merge av PR #67.

## Verifiering

Signerad random() med 16807 i Rust och NASM. Äldre patchar med slump får ändrat ljud. Konstantvikning bevarar observerbart tecken på noll. 337 tester godkända med cargo test --release --locked --no-fail-fast -- --include-ignored, även Win32. cargo fmt --check och cargo clippy --locked --all-targets -- -D warnings godkända.

target/rng-before och target/rng-after byggdes med pwsh, AGM 1.0.2 och Crinkler 3.0b. song ASM 34065 → 33289 byte och EXE 2318 → 2210 byte. song2 ASM 38085 → 37309 byte och EXE 2518 → 2402 byte. Slutlig export hashverifierad mot uppmätta ASM-filer. Båda renderade med tests/support/render.asm med ändliga ljudvärden. Ingen högtalaruppspelning.

## Lokalt och nästa steg

Bevara ospårade demos/songs/song.asm och song.exe samt song2.json, song2.asm och song2.exe. De är oförändrade. Lyssningsjämförelse återstår vid behov. PR #67 är mergad. git merge-base verifierade att ad66832 finns på origin/master. Endast SPEC.md och AGENTS.md ingår. git diff --cached --check godkänd, inga körningstester för dokumentändringen. PR #68 med fas 10.1 (2b27fa4) är mergad. Basen är master 652d62e. Git verifierade identiskt träd med den testade committen. Voice/Global har därefter implementerats på separat gren. På 6929b6b godkändes cargo build --release --locked och cargo test --release --locked --no-fail-fast -- --include-ignored (339 tester). ZIP verifierad mot GitHubs SHA-256. Uppackad Synthen.exe exporterade demon och NASM assemblerade den. Kvar är manuell kontroll av Tab/Shift+Tab och DSP-editorns storleksändring. Windows PowerShell 5.1 kräver att byggskriptet startas via pwsh -File. Lokal Crinkler ligger i AGM:s build-katalog.
Verifierat med git merge-base att f2abede från PR #65 finns på origin/master. PR:en innehåller MP3 och WAV i demos/audio och 14 nya demopatchar med guide i demos/patches. Tillfällig kontroll på 6929b6b med cargo test --release --locked --bin synthen demo_bank_check laddade samtliga, kompilerade stackkod och renderade en ton per patch i VM vid 48 kHz. Kontrollkoden är borttagen. ZIP och WAV ligger i target. Nästa steg är provlyssning.
Tre låtar (Side-Street, Switchyard, Pale-Orbit), fyra fristående noder i demos/nodes och demos/Three-Tracks.md tillkom. Alla tre exporterades med releasebygget från 6929b6b via --export-asm och renderades med tests/support/render.asm, ändliga stereosampel och toppnivå under 1. MP3 och Synthen-Three-Tracks.zip i target kontrollerade med ffmpeg respektive zipfile. Oberoende granskning utan blockerande fynd. Alla fyra ljudfiler avkodade med FFmpeg. Manuell lyssning återstår.
PR #66 (4164b01) mergades till master med README.md med länk till Early Access 2 och två PNG i docs/screenshots. Fångade via Designer.draw och Screen.footer på 1910d60 med tillfällig readme_capture som sedan togs bort.
På koden för 10.1 godkändes 348 tester med cargo test --release --locked --no-fail-fast -- --include-ignored, cargo fmt --check och cargo clippy --locked --all-targets -- -D warnings. Oberoende granskning fann risk med äldre hz-reglage, åtgärdad och regressionstestad. Export av demos/songs/song.json till target/osc-final.asm hashidentisk med target/ea2-verify/demo.asm. Packad EXE 2210 byte med JDK 25, AGM och Crinkler. Ingen högtalarprovning. Äldre patchar med tätt placerade noder kan behöva ny layout när Osc blir högre.

## Fas 10.6 på feature/global-nodes

Fas 10.6 utgår från 652d62e. Ändringar i graf, designer, VM, stackspelare, export, tester och dokumentation samt demos/Shared-Pulse.json. Oberoende granskning och efterkontroll av tysta spår och delade arrayer är klara. Befintliga ospårade demo-ASM, EXE och song2.json är orörda.

På slutlig kod godkändes cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings och cargo test --release --locked --no-fail-fast -- --include-ignored (361 godkända inklusive Win32). Export med releasebygget, JDK 25, AGM och Crinkler gav 2210 byte för song.json. Samma låt med ersatt första instrument, Shared Pulse med Voice respektive Global, gav 1992 och 2057 byte i target/phase-*.exe. Manuellt lyssningstest och visuell kontroll återstår. Externa Rust-anrop för låtar med helt tysta globala spår behöver exportens scoped-funktioner. Nästa steg är provspelning av Shared Pulse och sedan fas 10.2.
