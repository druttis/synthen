# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Fas 5 pågår. PR #8 är integrerad i master vid `4342eb0`. Grenen `feature/group-panels` bygger på `0416d49` från PR #9. GitHub visade fortfarande #9 som öppen vid kontroll. Kontrollera båda grenarna. Användaren hanterar merge.

I Patch väljer Shift+klick flera objekt. Ctrl+G grupperar, Open på gruppkortet går in i gruppen, Esc går upp och Ctrl+Shift+G löser upp vald grupp. Grupphierarkin lagras ovanpå en platt DSP-graf. Tab visar en egen panel för aktuell grupp inklusive undergrupper. Rotpanelen visar hela instrumentet. Pilarna i Panel väljer även dolda moduler.

## Verifiering

72 tester passerade med `cargo test --release --locked`, `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` och `cargo run -q -- --probe`. Testerna täcker bland annat klick, rendering till skärmbuffert, bibehållna stereosampel för hållen ton, flytt, portmappning och patchfiler. Visuell kontroll i Windows återstår. Undvik att stänga en användarsession med osparat arbete.

## Nästa steg vid ”fortsätt”

1. Kontrollera om panelgrenen är mergad i master och utgå från senaste integrerade kod.
2. Prova Code och gruppflödet i fönstret när skrivbordsåtkomst finns.
3. Fortsätt fas 5 enligt SPEC.md §5 med delade kompositdefinitioner, separata instanser och Make unique. Fler kontroller och modulbibliotek med miniatyrer återstår.
