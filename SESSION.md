# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 3d34d03 innehåller PR #35. Grenen feature/typed-params tar även med användarens speccommit a25dd8f. Användaren hanterar merge.

Typade param och nparam genererar reglage. Äldre param utan intervall behåller float. En gemensam slumpgenerator per spelare används i båda motorerna. Patch::compile förenklar fasta fristående noder före bytekodsgenerering. Redigerbara grafer behåller sina reglage. Ingen hel låtexport, assembler eller AGM ännu.

## Verifiering

260 ordinarie och två separata tester passerade i release. Även fmt, Clippy, --probe och oberoende granskning klara. Startinstrumentet matchar VM över 24000 stereosamples. Ingen manuell lyssning.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Migrera fabriksreglage för OSC, ADSR och SVF med hänsyn till gamla patchar och ändlägen. Fortsätt med specialisering av hela grafen, döda parametrar och gemensam patchström. Prioritera död kod och konstantvikning före senare AGM-optimering för Crinkler. Static-noder med globalt tillstånd och direkt assembler är en framtida idé.
