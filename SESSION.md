# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 11 den 26 december 2026

feature/global-lanes från master 8513e5d. Inga öppna PR:er vid baskontrollen. Nästa steg är PR och merge till master.

Global i F4 kör före spåren i förhandslyssning, stack och x87. Ny demo Shared Motion. Äldre spårlokalt nodval via Shift + högerklick. Oberoende granskning utan blockerande fynd. Signalnamn använder förberäknade 64-bitars hashvärden i Rust, med teoretisk kollisionsrisk.

cargo fmt --check och cargo clippy --locked --all-targets -- -D warnings godkända. cargo test --release --locked --no-fail-fast -- --include-ignored godkände 434 tester. Därefter tillkom ett separat godkänt release-test shared_motion_matches_native_player med 240 000 stereoramar och högsta avvikelse 0,000000002 mot Rust. Originaldemons ASM byteidentisk med target/feedback-baseline.asm. Ingen manuell lyssning eller visuell kontroll.

Befintliga ospårade song.asm, song.exe, song2.asm, song2.exe och song2.json i demos/songs är orörda. Senaste release är v0.1.0-early-access.2. Ingen ny release publicerad.
