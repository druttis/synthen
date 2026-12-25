# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 6f3bad7 innehåller PR #28. Grenen feature/editable-synth lägger till [OSC, ADSR och SVF](docs/osc-svf.png) med Edit, param och random(). Äldre oscillatorer använder redigerbar pitch-kod för att bevara modulering. Användaren hanterar merge.

## Verifiering

193 ordinarie och två separata tester passerade i release. Även fmt, Clippy, VM-prov, oberoende granskning och visuell kontroll av skärmbufferten klara. Ingen manuell lyssning.

## Nästa steg vid ”fortsätt”

Kontrollera om synthändringarna är mergade i master. Återuppta fas 8 med kompakt stackkod och kanalval via OUT enligt §4 och §7. Jämför mot referensmotorn enligt §8. Återstående uppgifter i fas 5 och 6 finns i AGENTS.md.
