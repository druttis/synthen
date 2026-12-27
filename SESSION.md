# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 19 – Frekvensordnade opcodes, 27 december 2026

Gren feature/opcode-frequency från verifierad origin/master 351a645. Inga öppna PR:er vid grenkontrollen. Nästa steg är PR mot master och kontroll av testresultaten på GitHub.

Packningen jämför original, fallande och stigande opcode-frekvens. CLI-flaggan --opcode-orders anges sist efter övriga exportflaggor. Oberoende granskning utan blockerande fynd.

Release med --locked --target-dir target/build18 och --include-ignored gav 502 godkända tester. Efter utökad CLI-kontroll kördes det ändrade testet outlining_and_byte_pools_preserve_ordinary_variants separat med godkänt resultat. cargo fmt --check, clippy --release --locked --all-targets -- -D warnings, git diff --check och ordinarie PowerShell 7 tests/pack-song.ps1 godkända.

42 direkta Crinkler FAST-byggen utan AGM. Samtliga omordningar bitidentiska mot egen x87-referens före packning. Minsta EXE i byte i original/fallande/stigande ordning för song 2098/2098/2098 och Glass-Harbor 3386/3384/3389. En temporär PowerShell 5-anpassning verifierade dessutom 18 kandidater för Soundboard via AGM 1.0.2, JDK 25 och Crinkler. Alla tolv jämförelser bitidentiska. Specialized original valdes med 2088 byte. Hela kedjan med AGM och inlining i PowerShell 7 har inte körts.
