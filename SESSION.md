# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 540e3af innehåller PR #57. Grenen feature/neutral-operands tar bort neutral aritmetik efter koddelning och normaliserar enstaka läsställen direkt. Bevara användarens demos/songs/song.asm. Se demos/README.md. Bevara den lokala säkerhetskopian under demos/patches.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

319 tester passerade inklusive Win32. Demolåtens 737 280 stereoramar var bitidentiska med föregående export i alla tre varianter. Med AGM 1.0.2 och Crinkler 3.0b gav specialized 2 643 byte, shared 2 629 och hybrid 2 639.

Vid PR #49 passerade 295 tester i release inklusive Win32 mot låten från origin/master. Alla 737 280 stereoramar jämfördes med Rust, RMS-fel 0,0000000037. Patchströmmen gick från 2 141 till 136 byte och .text + .data från 4 454 till 4 258 byte före packning. .bss är 386 468 byte.

## Nästa steg vid ”fortsätt”

Kontrollera merge av feature/neutral-operands. Fas 8.8 gäller fortfarande jämförelse med och utan AGM. För de tre nodstrategierna behöll AGM 1.0.2 ursprunglig kod vid varje länkning.
