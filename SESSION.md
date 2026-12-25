# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Fas 5 pågår. Master vid `05e0217` innehåller grupper och gruppaneler från #9 och #10. Grenen `feature/shared-modules` bygger vidare med delade instanser. Användaren hanterar merge.

I Patch väljer Shift+klick flera objekt. Ctrl+G grupperar, Open på gruppkortet går in i gruppen, Esc går upp och Ctrl+Shift+G löser upp vald grupp. Tab visar aktuell frontpanel. På en markerad grupp skapar Instance en länkad instans. Make unique frigör trädet. Delningen gäller ett helt gruppträd åt gången.

Definitionens ID länkar samman instanser med samma interna struktur och medlemsordning. Varje instans materialiseras i den platta grafen med egna parametrar och eget DSP-state. Använd redigeringsmetoderna i `src/designer/model/shared.rs` för ändringar som ska spridas till alla instanser.

## Verifiering

79 tester passerade med `cargo test --release --locked`. Även `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` och `cargo run -q --release --locked -- --probe` passerade. Testerna täcker bland annat klick, separata ackumulatorer, delade ändringar och bibehållna stereosampel vid Make unique. Manuell kontroll i Windows återstår. En öppen debugkörning låste synthen.exe vid ombygge. Stäng inte användarens session.

## Nästa steg vid ”fortsätt”

1. Kontrollera om instansgrenen är mergad i master och utgå från senaste integrerade kod.
2. Prova Instance och Make unique i fönstret när skrivbordsåtkomst finns.
3. Fortsätt fas 5 enligt SPEC.md §5 med fler kontrolltyper och modulbibliotek med miniatyrer.
