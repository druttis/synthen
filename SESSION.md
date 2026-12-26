# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 12 den 26 december 2026

feature/export-phase-12 från master 7f7fa6f (PR #76). Inga öppna PR:er vid baskontrollen. Nästa steg är att publicera fas 12 mot master.

Fyra exportstrategier, valbar Voice Management och fördjupad sökning med -OptimizeCalls. Mätning i docs/export-optimization.md. Oberoende granskning utan blockerande fynd. F6 behåller specialiserad export.

Verifierat med cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings och cargo test --release --locked --no-fail-fast -- --include-ignored (449 tester). PowerShell 7 körde tests/pack-song.ps1 och tests/inline-asm.ps1. Tre låtar, 29 individuella prov och tre kombinationer med bitidentiskt ljud. Båda vinnande ASM-filerna matchade grundversionernas råa ljud, Shared Motion 2154 byte och song.json 2175 byte. Ljudet jämfördes före packning. Ingen manuell lyssning eller visuell kontroll av det nya låtvalet.

Ospårade demos/audio/Shared-Motion.mp3 och Tidvatten.mp3 samt song.asm, song.exe, song2.asm, song2.exe och song2.json i demos/songs är utanför ändringen. Ingen ny release. En möjlig fortsättning är att sprida Global-konstanter före greneliminering i grafen.
