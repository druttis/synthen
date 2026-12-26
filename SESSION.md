# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 17 den 26 december 2026

feature/project-dsp från master 2d09dfc efter PR #81. Nästa steg är PR och merge till master.

Project DSP i patchvyn, sparad projektkod, sex utbytbara biblioteksfunktioner och delat minne för Pre, Voice och Post. docs/project-dsp.md och demos/project-dsp.dsp visar användning och mätningar. Koden expanderas först. Upprepade säkra x87-block provas som delrutiner automatiskt. Ingen garanti att en hel källfunktion motsvarar ett anrop.

Oberoende granskning och återkontroll av rättade index, routad förhandslyssning och tecknet på noll. cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings och cargo test --target-dir target/build17 --release --locked --no-fail-fast -- --include-ignored godkända (489 tester). PowerShell 7 tests/pack-song.ps1 godkänt. Crinkler valde 2301 byte bland tolv kandidater för song.json med demos/project-dsp.dsp. Två mätserier gav bitidentiskt ljud mellan bas och delade block över 737280 stereoramar. Ingen manuell lyssning eller manuell GUI-kontroll. Rust-anrop som delar spelarens tillstånd använder numera PlayerState.

Ospårade demos/audio/Shared-Motion.mp3 och Tidvatten.mp3 samt song.asm, song.exe, song2.asm, song2.exe och song2.json i demos/songs är orörda. Ingen ny release. Ett öppet verifieringssteg är fas 8.8, mätning med och utan AGM.
