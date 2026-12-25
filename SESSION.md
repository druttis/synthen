# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 7dea8a8 innehåller PR #21. Grenen feature/patch-pool har [patchpool i trackern](docs/patch-pool.png). F2 öppnar aktuellt spårs instrument. Aktiv graf finns i Designer.model, övriga i Tracker.instruments. Save Song skriver version 2 och läser också version 1. Användaren hanterar merge.

## Verifiering

145 ordinarie tester och två separata tester passerade i release. Även fmt, Clippy, VM-prov, oberoende granskning och visuell kontroll av skärmbufferten klara. Ingen manuell lyssning.

## Nästa steg vid ”fortsätt”

Kontrollera om patchpoolen är mergad i master. Utgå från senaste integrerade kod. Fortsätt med namn och färger för tracks och patterns enligt §2. Redigerbara fabriksmallar, normaliserade exportparametrar, sektionsrouting och ASM-export återstår enligt fasplanen.
