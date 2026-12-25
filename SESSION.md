# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 6b20b1a innehåller PR #38. Grenen feature/factory-modin inför Phase Mod och Ratio Mod i OSC samt Freq Mod och Res Mod i SVF. Åtta reglage och högst sex kabelingångar per nod. Modulationsdjup börjar på noll. Användaren hanterar merge.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

239 ordinarie tester och två separata Windows-tester passerade i release. Även fmt, Clippy, --probe och oberoende granskning klara. LFO som driver de fyra modulationsingångarna matchar VM över 4096 stereosamples med stackdjup 6. Ingen manuell lyssning.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Fortsätt med återstående fabriksreglage och export av fasta grafer. Prioritera död kod, konstantvikning och oanvända parametrar före AGM-optimering för Crinkler.
