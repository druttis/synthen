# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 57a1eb0 innehåller PR #49. Grenen feature/node-pool lägger till Library → Project, namngivna DSP-varianter, Edit All Instances och NASM-alias. Bevara den lokala säkerhetskopian under demos/patches.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

304 tester passerade i release inklusive Win32. Clippy och formatkontroll godkända. Demolåten exporterades med namngivna alias och assemblerades med NASM -Werror.

Vid PR #49 passerade 295 tester i release inklusive Win32 mot låten från origin/master. Alla 737 280 stereoramar jämfördes med Rust, RMS-fel 0,0000000037. Patchströmmen gick från 2 141 till 136 byte och .text + .data från 4 454 till 4 258 byte före packning. .bss är 386 468 byte.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Nästa steg är 8.8. Se https://github.com/druttis/agm/issues/1. Lokal AGM i C:/dev/druttis/java/agm med JDK 25 avvisade dw patch_0 - patches_data och FNSAVE i isolerad kod. Undersök ett säkert gränssnitt för kodavsnitt. Verifiera ljud före och efter och rapportera Crinkler-storlek separat.
