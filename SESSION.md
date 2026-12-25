# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Fas 5 pågår. Master vid `b456130` innehåller [XY och oscilloskop](docs/xy-scope.png) från #14. Grenen `feature/library-metadata` lägger till [egna bilder och taggar](docs/module-details.png). Högerklicka i listan eller rutnätet för att redigera. Projektgruppers metadata följer definitionen. För fabriksmoduler och inlästa filer gäller ändringarna under sessionen. Användaren hanterar merge.

I Patch öppnar Library rutnätet och mellanslag snabbsökningen. F12 är panik. Markera en grupp och öppna Library för Save module. Load module läser en eller flera fristående JSON-filer. Favoriter, historik och inlästa filer gäller sessionen. En infogad modul sparas i patchen utan beroende på originalfilen. Projektgrupper kopieras från biblioteket. Använd Instance i Patch för delning. Ändringar i delade träd ska gå via `src/designer/model/shared.rs`.

## Verifiering

107 tester passerade med `cargo test --release --locked`. Även `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` och `cargo run -q --release --locked -- --probe` passerade. Oberoende granskning och visuell kontroll av taggredigerarens skärmbuffert är klara. Manuell kontroll av Windows bilddialog återstår. Stäng inte användarens session vid låst debugprogram.

## Nästa steg vid ”fortsätt”

1. Kontrollera om metadatagrenen är mergad i master och utgå från senaste integrerade kod.
2. Fortsätt fas 5 enligt SPEC.md §5 med visningslägen per nod (Expanded, Compact, Minimal). GUI-komponenter i schemat återstår också.
