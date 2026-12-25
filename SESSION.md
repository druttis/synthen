# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Fas 5 pågår. Master vid `97e85ab` innehåller [modulbiblioteket](docs/module-library.png) från #13. Grenen `feature/xy-scope` lägger till [XY och oscilloskop](docs/xy-scope.png). Välj en modul i Panel och klicka på + XY följt av två ingångar eller + Scope för signalutgången. De första fyra oscilloskopen i panelen är aktiva. Användaren hanterar merge.

I Patch öppnar Library rutnätet och mellanslag snabbsökningen. F12 är panik. Markera en grupp och öppna Library för Save module. Load module läser en eller flera fristående JSON-filer. Favoriter, historik och inlästa filer gäller sessionen. En infogad modul sparas i patchen utan beroende på originalfilen. Projektgrupper kopieras från biblioteket. Använd Instance i Patch för delning. Ändringar i delade träd ska gå via `src/designer/model/shared.rs`.

## Verifiering

100 tester passerade med `cargo test --release --locked`. Även `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` och `cargo run -q --release --locked -- --probe` passerade. Oberoende granskning och visuell kontroll av frontpanelens skärmbuffert är klara. Manuell kontroll i Windows med ljudenhet återstår. Stäng inte användarens session vid låst debugprogram.

## Nästa steg vid ”fortsätt”

1. Kontrollera om XY-grenen är mergad i master och utgå från senaste integrerade kod.
2. Fortsätt fas 5 enligt SPEC.md §5 med egna miniatyrbilder och redigerbara taggar. GUI-komponenter i schemat och visningslägen per nod återstår också.
