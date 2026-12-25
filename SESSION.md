# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 16dc1d2 innehåller PR #24. Grenen feature/tracker-timing har [tidsinställningar](docs/timing.png) via RPB och ROWS i transportfältet vid stopp. Standard 4 och 64. Förkortning som tar bort noter eller OFF kräver ett aktivt klick i dialogen. Användaren hanterar merge.

## Verifiering

163 ordinarie tester och två separata tester passerade i release. Även fmt, Clippy, VM-prov, oberoende granskning och visuell kontroll av skärmbufferten klara. Inmatning testad automatiskt.

## Nästa steg vid ”fortsätt”

Kontrollera om tidsinställningarna är mergade i master. Utgå från senaste integrerade kod. Börja fas 7 med spårmixer enligt §2 och §4. Håll nivå och panorering per spår oberoende av delade patchar. Behåll kompatibilitet med äldre låtar. Effect lanes och sektionsrouting följer. Återstående uppgifter i fas 5 och 6 finns i AGENTS.md.
