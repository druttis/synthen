# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 5376b30 innehåller PR #20 med beständiga variabler, OSC och ADSR. Grenen docs/patch-export dokumenterar nästa arkitekturbeslut i SPEC.md §§4, 5, 7 och verifieringsfallen i §8. Användaren hanterar merge.

Detta är designbeslut. Redigerbara fabriksmallar, normaliserade exportparametrar, sektionsrouting och ASM-export är ännu inte implementerade. Respektera öppna frågor om kodning av exakta ändpunkter och bipolära reglage.

## Nästa steg vid ”fortsätt”

Kontrollera om dokumentationsgrenen är mergad i master. Utgå från senaste integrerade kod. Fortsätt med patchpool och individuellt patchval per spår. Flera spår ska kunna dela en patch men ha egna voices och egna destinationer. Bevara inläsning av äldre låtar.
