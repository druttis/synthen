# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 54108ec innehåller PR #36. Grenen feature/stereo-ports tar även med användarens speccommit d07ff0a. Användaren hanterar merge.

Patch har en platt nodgraf och ett bibliotek för enskilda noder. Panel, grupper och delade modulinstanser är borttagna enligt användarens beslut. Äldre patchar och låtar behåller graf och ljud vid inläsning. Vid omsparning utgår grupp- och panelfält. Ny FX kopplar Audio Input via stereonivå till Audio Output. Flera synliga utgångar följer portnamn vid kodändring.

## Verifiering

226 ordinarie tester och två separata Windows-tester passerade i release. Även fmt, Clippy, --probe och kodgranskning klara. Ingen manuell lyssning.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Migrera fabriksreglage för OSC, ADSR och SVF med hänsyn till gamla patchar och ändlägen. Fortsätt med specialisering av hela grafen, döda parametrar och gemensam patchström. Prioritera död kod och konstantvikning före AGM-optimering för Crinkler.
