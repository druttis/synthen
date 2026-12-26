# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Lokal master och origin/master är på 26de00c. Inga öppna PR:er. Early Access 1 publicerades från 04213bf. Därefter tillkom README.md och ändrat antal tracks i demolåten. F6 exporterar ASM.

## Verifiering

På 26de00c byggdes användarens befintliga demos/songs/song.asm med pwsh 7.7.1, JDK 25, tools/build-song.ps1, AGM 1.0.2 och Crinkler 3.0b. song.exe blev 2 318 byte. ASM-filens SHA-256 var oförändrad. Spelaren startades inte. Testsviten kördes senast på 04213bf med 336 godkända tester.

## Lokalt och nästa steg

Bevara ospårade demos/songs/song.asm och song.exe. Endast SESSION.md ändrad bland spårade filer. Windows PowerShell 5.1 kräver att skriptet startas via pwsh -File. README:s Crinkler-sökväg är ett exempel. Den lokala kopian låg under AGM:s build-katalog och kan försvinna vid rensning. Vid nästa bygge, kontrollera sökvägen och verifiera uppspelningen om användaren önskar det.
