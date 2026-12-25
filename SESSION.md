# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 726878d innehåller PR #17. Grenen feature/sequence har [redigerbar sekvens](docs/sequence.png). Duplicate delar pattern, Unique kopierar. Struktur ändras vid stopp. Edit mode låter användaren redigera en annan position än den som spelar. Låtformatet är fortfarande version 1 med en gemensam patch. Användaren hanterar merge.

## Verifiering

125 tester passerade med cargo test --release --locked. Ett separat Windows-test hoppades över. Även fmt, Clippy med -D warnings och VM-provet passerade. Oberoende granskning och visuell kontroll av skärmbufferten är klara. Ingen manuell lyssning. Stäng inte användarens session vid låst debugprogram.

## Nästa steg vid ”fortsätt”

Kontrollera om sekvensgrenen är mergad i master och utgå från senaste integrerade kod. Fortsätt med patchpool och individuellt patchval per spår. Flera spår ska kunna dela en patch men ha egna voices. Bevara inläsning av äldre låtar.
