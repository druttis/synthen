# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Fas 5 pågår. Master vid `bb5d05e` innehåller delade instanser från #11. Grenen `feature/panel-controls` lägger till kontrolltyper. Klicka på typknappen i ett fristående reglages rubrik för att växla mellan Slider, Knob, Button, Select och Display. Se [skärmbilden](docs/panel-controls.png). Användaren hanterar merge.

I Patch väljer Shift+klick flera objekt. Ctrl+G grupperar, Open på gruppkortet går in i gruppen, Esc går upp och Ctrl+Shift+G löser upp vald grupp. Tab visar aktuell frontpanel. På en markerad grupp skapar Instance en länkad instans. Make unique frigör trädet. Delningen gäller ett helt gruppträd åt gången.

Definitionens ID länkar samman instanser med samma interna struktur och medlemsordning. Varje instans materialiseras i den platta grafen med egna parametrar och eget DSP-state. Använd redigeringsmetoderna i `src/designer/model/shared.rs` för ändringar som ska spridas till alla instanser.

## Verifiering

83 tester passerade med `cargo test --release --locked`. Även `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` och `cargo run -q --release --locked -- --probe` passerade. Testerna täcker bland annat klick, separata ackumulatorer, delade ändringar och bibehållna stereosampel vid Make unique. Skärmbufferten är visuellt kontrollerad för alla fem typer. Manuell kontroll i Windows återstår. En öppen debugkörning låste synthen.exe vid ombygge. Stäng inte användarens session.

## Nästa steg vid ”fortsätt”

1. Kontrollera om kontrollgrenen är mergad i master och utgå från senaste integrerade kod.
2. Prova kontrolltyperna i fönstret när skrivbordsåtkomst finns.
3. Fortsätt fas 5 enligt SPEC.md §5 med modulbibliotek och miniatyrer. XY-kontroller och oscilloskop återstår också.
