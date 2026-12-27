# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Direktlänkning med Crinkler

Gren feature/direct-crinkler med bas 3e31459. Direkt NASM och Crinkler INSTANT, verifierat med PowerShell 7 tests/song-exe.ps1 både med och utan Crinkler, tests/pack-song.ps1 och två tysta 600 ms WinMM-prov. Oberoende granskning genomförd. Nästa steg är PR och merge.

song.json med -SizeBudget 100 -OptimizeCalls -Outline gav 463 byggen och 2124 byte i target/song100/song.exe. Inlining lämnade endast fyra tillämpliga extra varianter. Separat kontroll av 23 från lokal song.asm och 42 från ny export gav 2120 respektive 2101 byte, minsta paret i target/song100/best. Vinnarna jämförda mot hela ljudet från ursprunglig song.asm.

## Fas 20 – Win32-export, 27 december 2026

PR #86 mergad på 3e31459. Rust genererar storleksvarianter. Den separata FAST-mätningen gav 1966 byte för song.json med bitidentiskt ljud. Se tools/size20/README.md och results.md. 517 Rust-tester godkända med --include-ignored.
