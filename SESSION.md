# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 3232fec innehåller PR #52. Grenen feature/inline-x87 skriver ut korta x87-operationer direkt i nodrutinerna. Se demos/README.md. Bevara den lokala säkerhetskopian under demos/patches.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

Demolåten med samma play.obj, AGM 1.0.2-preview.3 och Crinkler 3.0b gick från 2 923 till 2 676 byte. Kod och initialiserade data ökade från 4 258 till 4 703 byte. Samtliga 737 280 stereoramar var bitidentiska. AGM valde originalet i båda fallen. Preview-versionen testades separat, tools/agm.ps1 är kvar på 1.0.1.

Vid PR #49 passerade 295 tester i release inklusive Win32 mot låten från origin/master. Alla 737 280 stereoramar jämfördes med Rust, RMS-fel 0,0000000037. Patchströmmen gick från 2 141 till 136 byte och .text + .data från 4 454 till 4 258 byte före packning. .bss är 386 468 byte.

## Nästa steg vid ”fortsätt”

Kontrollera merge av feature/agm-102. Den grenen ersätter tidigare versionsuppgifter med AGM 1.0.2. Se demos/README.md för -Crinkler. Utvärdera 8.8 vidare när AGM kan välja en optimerad kandidat för låtmodulen. Hittills har både preview.3 och 1.0.2 valt originalet med Layout-sensitive code or data.
