# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 16 den 26 december 2026

feature/short-random från master d8373bb efter PR #80. Nästa steg är PR och merge till master.

Ny slumpsekvens med 32-bitars tillstånd och 16-bitars utvärde. Sex instruktioner inklusive ret på 15 byte i NASM. Filer med slumpad fas eller brus kan låta annorlunda. docs/export-optimization.md visar hela Crinkler-filen med separat anrop och inlining av random_float. song.json 2208/2203 byte, Relay-Room 3671/3658 byte. Använd -OptimizeCalls för anropssökning.

Oberoende granskning utan blockerande fynd, cargo fmt --check och clippy godkända. Av 471 releasetester inklusive ignorerade hade ett test gamla tecken för slumpsekvensen. Efter justerad testvektor passerade alla tio i stack_fold vid omkörning. Win32-rendering av båda låtarna med inlining samt båda bytepoolerna gav samma stereobitar som nya basen. Ingen manuell lyssning. Pre, Voice och Post är diskuterade benämningar, inget namnbyte i gränssnittet.

Ospårade demos/audio/Shared-Motion.mp3 och Tidvatten.mp3 samt song.asm, song.exe, song2.asm, song2.exe och song2.json i demos/songs är orörda. Ingen ny release. Ett öppet verifieringssteg är fas 8.8, mätning med och utan AGM.
