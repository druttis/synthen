# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 89f8b3a innehåller PR #54. Grenen feature/phase-intrinsics bygger på feature/afract och inför heltalsfas i fabriks-Osc. Se demos/README.md. Bevara den lokala säkerhetskopian under demos/patches.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

314 tester passerade inklusive Win32. Med AGM 1.0.2 och Crinkler 3.0b minskade demolåten från 2 676 till 2 651 byte. Det är 4 600 byte kod och data före packning. Alla 737 280 stereoramar matchade heltalsexperimentet. Den tidigare flyttalsfasen ger ett annat resultat.

Vid PR #49 passerade 295 tester i release inklusive Win32 mot låten från origin/master. Alla 737 280 stereoramar jämfördes med Rust, RMS-fel 0,0000000037. Patchströmmen gick från 2 141 till 136 byte och .text + .data från 4 454 till 4 258 byte före packning. .bss är 386 468 byte.

## Nästa steg vid ”fortsätt”

Kontrollera merge av feature/agm-102. Den grenen ersätter tidigare versionsuppgifter med AGM 1.0.2. Se demos/README.md för -Crinkler. Utvärdera 8.8 vidare när AGM kan välja en optimerad kandidat för låtmodulen. Hittills har både preview.3 och 1.0.2 valt originalet med Layout-sensitive code or data.
