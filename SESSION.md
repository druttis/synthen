# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 14 den 26 december 2026

feature/phase-14-outlining från master 05740b9 efter PR #78. Nästa steg är PR och merge till master.

Valfri outlining i export och packning med stöd för inlining. F6 är oförändrad. Oberoende granskning klar efter rättningar för lika storlek och CSV med decimalkomma. docs/outlining.md visar mätningarna. Basvarianterna vann på båda låtarna. Crinkler valde 2210 byte för song.json. Alla 14 ASM-filer i mätningarna matchade slutbygget.

Verifierat med cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings och cargo test --target-dir target/build14 --release --locked --no-fail-fast -- --include-ignored (468 godkända). Separat byggkatalog eftersom ordinarie releasefil användes vid byggstart. tests/pack-song.ps1 och tests/inline-asm.ps1 på parametriserad song.json godkända. Bitidentiska Win32-renderingar före packning i båda precisionslägena. Ingen manuell lyssning.

Ospårade demos/audio/Shared-Motion.mp3 och Tidvatten.mp3 samt song.asm, song.exe, song2.asm, song2.exe och song2.json i demos/songs är orörda. Ingen ny release. Ett öppet verifieringssteg är fas 8.8, mätning med och utan AGM.
