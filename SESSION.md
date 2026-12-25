# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 9ccf2dc innehåller PR #22. Grenen feature/tracker-labels har [namn och färger](docs/tracker-labels.png) via dubbelklick på spårrubrik eller patternrad. Unique behåller namn och färg. Befintligt låtformat v2 används. Användaren hanterar merge.

## Verifiering

150 ordinarie tester och två separata tester passerade i release. Även fmt, Clippy, VM-prov, oberoende granskning och visuell kontroll av skärmbufferten klara. Ingen manuell provning av mus och tangentbord i fönstret.

## Nästa steg vid ”fortsätt”

Kontrollera om namn- och färggrenen är mergad i master. Utgå från senaste integrerade kod. Fortsätt med namngivna, fällbara sektioner i sekvensen enligt §2. Redigerbara fabriksmallar, normaliserade exportparametrar, sektionsrouting och ASM-export återstår enligt fasplanen.
