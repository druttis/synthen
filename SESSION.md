# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 1922891 innehåller PR #42. Grenen feature/tracker-fx tar bort mixern och leder även förhandslyssning genom valt tracks FX och Master. F4 visar routing, + FX skapar lane och stereopatch med neutral nivå. Välj destination på tracket och öppna Edit för att höra reglageändringar. X tar bort en patch med bekräftelse och DEL tar bort en FX-lane men behåller patchen.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

255 ordinarie tester och två separata Windows-tester i release. Se särskilt testerna av hållen ton, delad FX med separata tillstånd, borttagning och återläsning. fmt, Clippy, --probe och oberoende granskning klara. Ingen manuell lyssning med fysisk MIDI-enhet.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Fortsätt med återstående fabriksreglage enligt §7. Inför låtexport måste borttagning av slumputtag bedömas över alla patchar som delar generator. Återstående fabriksreglage och gemensam patchström finns i AGENTS.md.
