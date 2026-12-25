# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid `6d92344` innehåller PR #15. Grenen `feature/window-node-views` har storleksändring av fönstret och [tre nodvyer](docs/node-views.png). Startstorlek 1280 × 800 när skärmen tillåter det. Välj nod i Patch och klicka på läget i verktygsraden. Användaren hanterar merge.

I Patch öppnar mellanslag sökning och F12 är panik. Panel har XY och Scope. Använd Instance för delning och metoderna i `src/designer/model/shared.rs` för ändringar som ska spridas. Fönstret använder dynamisk pixelbuffert och logiska muskoordinater.

## Verifiering

113 tester passerade med `cargo test --release --locked`. Det separata Windows-testet passerade med `cargo test --locked --bin synthen native_window_resizes -- --ignored`. Även fmt, Clippy med -D warnings och VM-provet passerade. Oberoende granskning och visuell kontroll av skärmbufferten är klara. Stäng inte användarens session vid låst debugprogram.

## Nästa steg vid ”fortsätt”

1. Kontrollera om fönstergrenen är mergad i master och utgå från senaste integrerade kod.
2. Börja fas 6 enligt SPEC.md med trackervy och ett spelbart pattern. Utgå från befintlig projektmodell och Cell. Prioritera noter, OFF, velocity och uppspelning. Återstående GUI-komponenter i schemat kan göras senare.
