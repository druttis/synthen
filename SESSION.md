# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 680fabd innehåller PR #40. Grenen feature/fixed-graphs specialiserar en enskild patch med designerns värden via Model::build_fixed_stack. Editorn har fortsatt redigerbara reglage.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

246 ordinarie tester och två separata Windows-tester passerade i release. fmt, Clippy och --probe klara. Startpatchen går från 408 till 356 byte och från 28 till 15 platser per voice med identiskt ljud och röstantal under 24 000 samplingar.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Fortsätt med konstantvikning över kablar där källan är bevisat konstant. Bevara första samplet vid återkoppling. Inför låtexport måste borttagning av slumputtag bedömas över alla patchar som delar generator. Återstående fabriksreglage och gemensam patchström finns i AGENTS.md.
