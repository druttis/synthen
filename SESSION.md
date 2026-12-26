# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 10.4 den 26 december 2026

feature/stereo-dynamics från master 1578a53 efter PR #71. Klar för PR till master. Senaste publicerade version är v0.1.0-early-access.2.

Sju redigerbara stereoeffekter i Library med F1-hjälp. Chorus, Flanger, Phaser, Comb Filter, EQ, Compressor och Limiter. Oberoende granskning klar. Lång återhämtning i dynamiknoderna bevarar små förstärkningsändringar med ackumulerad avrundningsrest.

På slutlig kod godkändes cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings och cargo test --release --locked --no-fail-fast -- --include-ignored (396 tester inklusive Win32). Alla sju nya effekter gav samma samplevärden i Win32 och Rust i exporttestet. Export av demos/songs/song.json till target/stereo-final.asm hashidentisk med target/synthesis-final.asm från 10.3. Ingen ny packning, visuell kontroll eller provlyssning.

Befintliga ospårade song.asm, song.exe, song2.asm, song2.exe och song2.json i demos/songs är orörda. Nästa steg är fas 10.5 med bibliotekskategorier, fabriksinstrument, effektpatchar och demolåtar. Provlyssning av 10.2–10.4 och Shared Pulse återstår.
