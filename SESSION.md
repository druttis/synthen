# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid bd45d3a innehåller PR #43. Grenen feature/delay-reverb lägger till Delay / Reverb som redigerbar DSP-nod med en gemensam buffert på 96 000 element. Se §5 och F1. Tiden anges i ms. Stora tids- eller lägesändringar kan höras eftersom bufferten återanvänds.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

262 tester inklusive Windows-testerna passerade i release. Fem impulstester jämför Delay / Reverb i referens-VM och fast stackgraf. Clippy, --probe och oberoende granskning klara. Ingen manuell lyssning.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Fortsätt med återstående fabriksreglage enligt §7. Inför låtexport måste borttagning av slumputtag bedömas över alla patchar som delar generator. Återstående fabriksreglage och gemensam patchström finns i AGENTS.md.
