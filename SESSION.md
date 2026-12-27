# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 21 – Inbyggd packning, 27 december 2026

Verifierad på feature/native-packing med bas 9e2fa0f. Nästa steg är PR, merge och kontroll av origin/master. F6 och CLI delar sökning. Se docs/native-packing.md för mätningar. Snabb ASM fungerar utan externa verktyg. En separat releasekopia finns i target/phase21/Synthen.exe. Användarens redan startade target/release/synthen.exe och egna filer har lämnats orörda.

542 Rust-tester med --locked --release --target-dir target/build20 -- --include-ignored och SYNTHEN_TEST_CRINKLER. Clippy --locked --release --all-targets -- -D warnings, cargo fmt --check och PowerShell 7 tests/pack-song.ps1 godkända. Oberoende granskning slutförd. Dialogen kontrollerad via tangentbord, mushändelser och pixelbuffert i tester. Verifierade Win32 och återbyggen med NASM och Crinkler 3.0b. song 2101 byte, Glass-Harbor 3568. Uppskjuten verifiering gav samma vinnare som fullständig kontroll.

## Direktlänkning med Crinkler

PR #87 mergad från feature/direct-crinkler med bas 3e31459. Lokal master och origin/master verifierade på 37e8482. Direkt NASM och Crinkler INSTANT, verifierat med PowerShell 7 tests/song-exe.ps1 både med och utan Crinkler, tests/pack-song.ps1 och två tysta 600 ms WinMM-prov. Oberoende granskning genomförd. Möjligt nästa steg är att jämföra varianter både före och efter inlining.

song.json med -SizeBudget 100 -OptimizeCalls -Outline gav 463 byggen och 2124 byte i target/song100/song.exe. Inlining lämnade endast fyra tillämpliga extra varianter. Separat kontroll av 23 från lokal song.asm och 42 från ny export gav 2120 respektive 2101 byte, minsta paret i target/song100/best. Vinnarna jämförda mot hela ljudet från ursprunglig song.asm.

## Fas 20 – Win32-export, 27 december 2026

PR #86 mergad på 3e31459. Rust genererar storleksvarianter. Den separata FAST-mätningen gav 1966 byte för song.json med bitidentiskt ljud. Se tools/size20/README.md och results.md. 517 Rust-tester godkända med --include-ignored.
