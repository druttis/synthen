# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 20 – Win32-export, 27 december 2026

Verifierad på feature/packed-layout med bas daed7f7. Nästa steg är PR, merge och kontroll av origin/master. Lokal song.asm och övrigt användarmaterial är bevarade.

Rust genererar storleksvarianter. PowerShell 7 jämför valfritt fler kandidater med -SizeBudget. Resultat och metoder finns i tools/size20/README.md och results.md. Ny song.json-export med direktlänkad Crinkler FAST gav 1966 mot 2098 byte och bitidentisk PCM. Lokala filer under target/f20/currentbench/winner. Separat AGM-återbygge av äldre Rust-kandidat gav 2116 byte. Komplett AGM-sökning med alla strategier och inlining har inte körts.

517 godkända Rust-tester med --locked --release --target-dir target/build20 och --include-ignored. cargo fmt --check, Clippy med --all-targets --release --locked -D warnings, PowerShell 7 tests/pack-song.ps1 och Python-tester godkända. WinMM-provet kördes separat inklusive felretur. Oberoende granskning ledde till bevarad position för Exporter och exakt markörrad för värdval.

## Fas 19 – Frekvensordnade opcodes, 27 december 2026

PR #85 mergad från feature/opcode-frequency (04eab19, bas 351a645). Lokal master och origin/master verifierade på 073cead. GitHub rapporterade inga körningar för committen. Nästa kontroll är full packning med AGM och inlining i PowerShell 7.

Packningen jämför original, fallande och stigande opcode-frekvens. CLI-flaggan --opcode-orders anges sist efter övriga exportflaggor. Oberoende granskning utan blockerande fynd.

Release med --locked --target-dir target/build18 och --include-ignored gav 502 godkända tester. Efter utökad CLI-kontroll kördes det ändrade testet outlining_and_byte_pools_preserve_ordinary_variants separat med godkänt resultat. cargo fmt --check, clippy --release --locked --all-targets -- -D warnings, git diff --check och ordinarie PowerShell 7 tests/pack-song.ps1 godkända.

42 direkta Crinkler FAST-byggen utan AGM. Samtliga omordningar bitidentiska mot egen x87-referens före packning. Minsta EXE i byte i original/fallande/stigande ordning för song 2098/2098/2098 och Glass-Harbor 3386/3384/3389. En temporär PowerShell 5-anpassning verifierade dessutom 18 kandidater för Soundboard via AGM 1.0.2, JDK 25 och Crinkler. Alla tolv jämförelser bitidentiska. Specialized original valdes med 2088 byte. Hela kedjan med AGM och inlining i PowerShell 7 har inte körts.
