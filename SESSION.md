# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-26

Master vid 4dbb81b innehåller PR #46. Grenen feature/shared-dsp delar patchkod och metadata separat. Större upprepade nodkroppar delar bytekod med CALL och RETURN. Lokal demos/songs/song.json var en ändrad patchfil vid testtillfället. Bevara lokala ändringar och använd vid behov låten från origin/master i en separat testkopia.

Användaren kräver inte bakåtkompatibilitet före första release. Inga parallella gamla mallar för OSC eller SVF. Äldre patchar med inkompatibla portuppsättningar kan avvisas.

## Verifiering

286 tester passerade i release inklusive Win32 mot låten från origin/master. Nativ delning av två noder med arrayer, loopar och random gav 4 000 identiska stereoramar mot Rust. Testet large_nodes_share_across_patches_only_when_constants_match gav 2 315 → 1 987 byte för .text + .data jämfört med PR #46. Demolåten gav 4 780 → 4 778 byte utan delade nodrutiner.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Nästa steg är 8.6. Lokal AGM i C:/dev/druttis/java/agm med JDK 25 avvisade dw patch_0 - patches_data och FNSAVE i isolerad kod. Undersök ett säkert gränssnitt för kodavsnitt. Verifiera ljud före och efter och rapportera Crinkler-storlek separat.
