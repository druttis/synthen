# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid c9ce131 innehåller PR #41. Grenen feature/wire-constants följer konstanta värden över framåtriktade kablar i fasta grafer. Blandade summor och återkoppling förblir dynamiska.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

250 ordinarie tester och två separata Windows-tester passerade i release. fmt, Clippy och --probe klara. Startpatchen går från 408 till 356 byte och från 28 till 15 platser per voice med identiskt ljud och röstantal under 24 000 samplingar.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Fortsätt med återstående fabriksreglage enligt §7. Inför låtexport måste borttagning av slumputtag bedömas över alla patchar som delar generator. Återstående fabriksreglage och gemensam patchström finns i AGENTS.md.
