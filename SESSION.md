# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 89e6b5b innehåller PR #48. Grenen feature/node-opcodes genererar låtspecifika x87-rutiner, instansoperander och stackkopplingar. Se demos/README.md. Lokal demos/songs/song.json var en ändrad patchfil vid testtillfället. Bevara lokala ändringar och använd vid behov låten från origin/master i en separat testkopia.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

295 tester passerade i release inklusive Win32 mot låten från origin/master. Alla 737 280 stereoramar jämfördes med Rust, RMS-fel 0,0000000037. Patchströmmen gick från 2 141 till 136 byte och .text + .data från 4 454 till 4 258 byte före packning. .bss är 386 468 byte.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Nästa steg är 8.8. Se https://github.com/druttis/agm/issues/1. Lokal AGM i C:/dev/druttis/java/agm med JDK 25 avvisade dw patch_0 - patches_data och FNSAVE i isolerad kod. Undersök ett säkert gränssnitt för kodavsnitt. Verifiera ljud före och efter och rapportera Crinkler-storlek separat.
