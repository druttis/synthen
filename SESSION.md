# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 54b3248 innehåller PR #34. Grenen feature/stack-delay kör arrayer och nästlade loopar i stackspelaren och kontrollerar budgeten för hela röstpoolen. Editorn använder referensmotorn. Ingen hel låtexport eller x87 ännu. Användaren hanterar merge.

## Verifiering

244 ordinarie och två separata tester passerade i release. Även fmt, Clippy, VM-prov och oberoende granskning klara. cargo run --release --locked -- --probe visar stereodelay med 126 byte kod, djup 3, 5 skalära platser och 2400 arrayelement per voice. 4800 stereosamples matchar både referensen och förväntat impulssvar.

## Nästa steg vid ”fortsätt”

Kontrollera om feature/stack-delay är mergad i master. Fortsätt fas 8 med normaliserade unipolära parametrar och samma precision i förhandslyssning enligt §7. Befintliga param är float i egna enheter. Bipolära reglage, väljare och exakt 1,0 är öppna frågor.
