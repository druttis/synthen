# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 8d51e2d innehåller PR #45. Grenen feature/x87-player lägger till en x87-spelare i NASM-exporten via F6 och CLI. Demolåten finns i demos/songs/song.json. Se demos/README.md.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

282 tester inklusive Windows och NASM passerade i release. Kör cargo test --release --locked -- --include-ignored. Demons 737 280 stereoramar jämfördes mot Rust med RMS-fel 0,0000000037. Spelaren anropas seriellt från värdprogrammet. För extrema sinusargument kan x87 ge stora fasfel.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Nästa steg är storleksoptimering och AGM. Mät .text och .data separat samt packad storlek innan du jämför varianter.
