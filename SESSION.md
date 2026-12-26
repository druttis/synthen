# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 9acad41 innehåller PR #47. Grenen feature/static-layout förberäknar röstminne och arrayoffset samt genererar LOAD_INT, ACTIVE och initiering för startvärden skilda från noll. Lokal demos/songs/song.json var en ändrad patchfil vid testtillfället. Bevara lokala ändringar och använd vid behov låten från origin/master i en separat testkopia.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

287 tester passerade i release inklusive Win32 mot låten från origin/master. Alla 737 280 stereoramar jämfördes med Rust, RMS-fel 0,0000000037. Demons .text + .data gick från 4 778 till 4 454 byte före packning. .bss gick från 395 036 till 394 684 byte.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Nästa steg är 8.7. Lokal AGM i C:/dev/druttis/java/agm med JDK 25 avvisade dw patch_0 - patches_data och FNSAVE i isolerad kod. Undersök ett säkert gränssnitt för kodavsnitt. Verifiera ljud före och efter och rapportera Crinkler-storlek separat.
