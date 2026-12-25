# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid d0213a5 innehåller PR #16. Grenen feature/tracker startar i [Tracker](docs/tracker.png). F2 växlar till instrumenteditorn. Esc växlar edit mode i Tracker. Mellanslag spelar eller stoppar loopen. F12 är panik. Save Song sparar pattern och patch. Användaren hanterar merge.

## Verifiering

121 tester passerade med cargo test --release --locked. Det separata Windows-testet passerade med cargo test --locked --bin synthen native_window_resizes -- --ignored. Även fmt, Clippy med -D warnings och VM-provet passerade. Oberoende granskning och visuell kontroll av skärmbufferten är klara. Ingen manuell lyssning. Stäng inte användarens session vid låst debugprogram.

## Nästa steg vid ”fortsätt”

Kontrollera om trackergrenen är mergad i master och utgå från senaste integrerade kod. Fortsätt fas 6 med flera patterns och redigerbar sekvens. Bevara första låtformatet vid inläsning. Exportens patternlängd ska vara osynlig för användaren.
