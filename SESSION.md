# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 10.5 den 26 december 2026

feature/factory-showcase från master c2abcea efter PR #72. Klar för PR till master. Senaste publicerade version är v0.1.0-early-access.2 och saknar de nya noderna.

Library har 13 kategorier för 48 fabriksnoder. Nio patchar och guide i demos/factory. Relay Room och Glass Harbor finns i demos/songs och som MP3 i demos/audio. Oberoende granskning klar utan blockerande fynd.

På slutlig kod godkändes cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings och cargo test --release --locked --no-fail-fast -- --include-ignored (401 tester inklusive Win32). Nio patchar testade i VM och båda stacklägena. Hela låtarna jämförda i Rust och Win32 med toppnivåer 0,427 och 0,345. MP3 från Win32 med +6 dB, båda avkodade med FFmpeg utan fel. Ingen manuell lyssning eller visuell kontroll.

Befintliga ospårade song.asm, song.exe, song2.asm, song2.exe och song2.json i demos/songs är orörda. Fas 10.6 om Voice och Global är redan klar. Nästa steg är fas 10.7 med föregående utgång från röst, spår och FX-lane samt fysisk modellering.
