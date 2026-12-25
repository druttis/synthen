# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid fac0438 innehåller PR #32. Grenen feature/stack-graph kompilerar designergrafer till stackkod via Model::build_stack. Ingen hel låtexport eller x87 ännu. Användaren hanterar merge.

## Verifiering

224 ordinarie och två separata tester passerade i release. Även fmt, Clippy, VM-prov och oberoende granskning klara. cargo run --release --locked -- --probe visar OSC → SVF → Output med 322 byte kod, djup 5, 24 floatplatser och 8 byte slumpminne per voice. 4096 stereosamples matchar referensen.

## Nästa steg vid ”fortsätt”

Kontrollera om stackgrafen är mergad i master. Fortsätt fas 8 med heltal, funktioner och aout för ADSR. Verifiera startpatchens signal och röstlivslängd mot referensmotorn.
