# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 3232fec innehåller PR #52. Grenen feature/inline-x87 skriver ut korta x87-operationer direkt i nodrutinerna. Se demos/README.md. Bevara den lokala säkerhetskopian under demos/patches.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

Demolåten med samma play.obj, AGM 1.0.2-preview.3 och Crinkler 3.0b gick från 2 923 till 2 676 byte. Kod och initialiserade data ökade från 4 258 till 4 703 byte. Samtliga 737 280 stereoramar var bitidentiska. AGM valde originalet i båda fallen. Preview-versionen testades separat, tools/agm.ps1 är kvar på 1.0.1.

Vid PR #49 passerade 295 tester i release inklusive Win32 mot låten från origin/master. Alla 737 280 stereoramar jämfördes med Rust, RMS-fel 0,0000000037. Patchströmmen gick från 2 141 till 136 byte och .text + .data från 4 454 till 4 258 byte före packning. .bss är 386 468 byte.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Nästa steg är 8.8. Se https://github.com/druttis/agm/issues/1. AGM 1.0.1 med JDK 25 och --features x87 klarar nu provfilen med dw, FNSAVE och FRSTOR. Demolåten stoppas vid resd patches_end - patches_data. Isolerade försök visar även problem med mov ecx, syn_bss_end - normalized och FTST. Undersök ett säkert gränssnitt för kodavsnitt. Verifiera ljud före och efter och rapportera Crinkler-storlek separat.
