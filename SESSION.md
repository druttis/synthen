# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 10.3 den 26 december 2026

feature/synthesis-tools från master 556ff5e efter PR #70. Klar för PR till master. Senaste publicerade version är v0.1.0-early-access.2.

24 redigerbara noder i Library med F1-hjälp. 13 verktyg, sex ljudkällor och fem modulationsnoder. Oberoende granskning klar efter rättning av avrundning för långa envelopetider vid 44,1 kHz.

På slutlig kod godkändes cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings och cargo test --release --locked --no-fail-fast -- --include-ignored (384 tester inklusive Win32). Sex ljudkällor via AD och Pan gav exakt samma resultat i Win32 och Rust utom FM Operator med maximalt absolut fel 5,96e-8. Export av demos/songs/song.json till target/synthesis-final.asm hashidentisk med target/digital-final.asm från 10.2. Ingen ny packning, visuell kontroll eller provlyssning.

Befintliga ospårade song.asm, song.exe, song2.asm, song2.exe och song2.json i demos/songs är orörda. Nästa steg är fas 10.4 med stereo, filter och dynamik. Provlyssning av 10.2, 10.3 och Shared Pulse återstår.
