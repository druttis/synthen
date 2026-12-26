# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 26f7d1f innehåller PR #56. Grenen feature/packed-variants jämför tre nodstrategier via tools/pack-song.ps1. Bevara användarens demos/songs/song.asm. Se demos/README.md. Bevara den lokala säkerhetskopian under demos/patches.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

317 tester passerade inklusive Win32. Demolåtens 737 280 stereoramar var bitidentiska i alla tre varianter. Med AGM 1.0.2 och Crinkler 3.0b gav specialized 2 651 byte, shared 2 660 och hybrid 2 672. PowerShell-tester inklusive låst exe och verklig Crinkler passerade.

Vid PR #49 passerade 295 tester i release inklusive Win32 mot låten från origin/master. Alla 737 280 stereoramar jämfördes med Rust, RMS-fel 0,0000000037. Patchströmmen gick från 2 141 till 136 byte och .text + .data från 4 454 till 4 258 byte före packning. .bss är 386 468 byte.

## Nästa steg vid ”fortsätt”

Kontrollera merge av feature/packed-variants. Fas 8.8 gäller fortfarande jämförelse med och utan AGM. För de tre nodstrategierna behöll AGM 1.0.2 ursprunglig kod vid varje länkning.
