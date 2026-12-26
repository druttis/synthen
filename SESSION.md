# Synthen – överlämning

Läs SPEC.md och följ AGENTS.md. Kontrollera Git och GitHub igen vid sessionsstart.

## Fas 15 den 26 december 2026

feature/normalized-literals från master 9df5a05 efter PR #79. Nästa steg är PR och merge till master.

Bytepool jämförs automatiskt med originalet. Crinkler på specialized med bas, EBX i .data och EBX i .bss gav song.json 2210/2239/2259 byte och Relay-Room 3665/3707/3731 byte. Basen vann båda. F6 oförändrad.

Clippy, 471 releasetester inklusive ignorerade samt PowerShell-mockar godkända. Efter byte från EQU till faktiska BSS-etiketter för AGM kördes riktade byte_pool-tester igen, inklusive Win32 för båda precisionerna, samt verklig packning av båda låtarna. Oberoende granskning utan blockerande fynd. Nästa uppdrag är kort random och mätning med inlining.

Ospårade demos/audio/Shared-Motion.mp3 och Tidvatten.mp3 samt song.asm, song.exe, song2.asm, song2.exe och song2.json i demos/songs är orörda. Ingen ny release. Ett öppet verifieringssteg är fas 8.8, mätning med och utan AGM.
