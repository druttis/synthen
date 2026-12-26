# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 10.8 den 26 december 2026

verification/synth-library från master 087bbfe efter PR #74. Klar för PR till master. Senaste publicerade version är v0.1.0-early-access.2 och saknar de nya noderna.

Fas 10 klar. Rapport i docs/library-verification.md och mätning via tools/measure-library.ps1. Utökade tester för äldre instrument och låtar, Voice och Global, ljudblocksgränser och 16 röster. Ingen ändring av ljudmotorn. Oberoende granskning utan blockerande fynd.

På slutlig testkod godkändes cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings och cargo test --release --locked --no-fail-fast -- --include-ignored --nocapture (425 tester inklusive Win32). Sju hela låtar jämförda med Rust. Originaldemons 737 280 stereoramar var byteidentiska med Early Access 2. Två mätserier gav samma åtta packade storlekar och ASM-hashar. Win32-ljudet verifierades före packning. Ingen manuell lyssning eller visuell kontroll.

Befintliga ospårade song.asm, song.exe, song2.asm, song2.exe och song2.json i demos/songs är orörda. Nästa öppna verifieringsuppgift i exportplanen är 8.8, jämförelse med och utan AGM. Ingen ny release publicerad.
