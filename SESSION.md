# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 542e003 innehåller PR #44. Grenen feature/song-asm lägger till NASM-data via F6 eller CLI och liveändringar i patchvyn med F5. Demolåten finns i demos/songs/song.json. Se demos/README.md.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

277 tester inklusive Windows och NASM passerade i release. Ett separat test av F6 i den riktiga Windows-dialogen verifierade avbryt och ny export av demon vid tangentuppsläpp. Clippy, fmt, --probe och oberoende granskning klara. Båda CLI-vägarna gav identisk ASM. Demons Win32-objekt innehåller 2 396 byte .data och 394 492 byte .bss. Ingen x87-spelare ännu.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Nästa steg är 8.3, en specialiserad x87-interpreter som använder OP_* och den datalayout som src/export genererar. Börja med en liten stereopatch och jämför den assemblerade spelarens samplingar med stackspelaren.
