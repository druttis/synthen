# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid dba8a6c innehåller PR #39. Grenen feature/signal-inputs ersätter Gain med Mul. Signalportar saknar reglage och läser noll utan kabel. Använd param för reglage och modin för modulationsdjup.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

241 ordinarie tester och två separata Windows-tester passerade i release. fmt, Clippy, --probe och oberoende granskning klara. Startpatchens 24 000 stereosamplingar och röstantal stämde mellan motorerna.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Fortsätt med återstående fabriksreglage och export av fasta grafer. Prioritera död kod, konstantvikning och oanvända parametrar före AGM-optimering för Crinkler.
