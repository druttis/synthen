# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid e6d302a innehåller PR #33. Grenen feature/stack-adsr kör hela startinstrumentet med ADSR och round-robin i stackspelaren. Editorn använder fortfarande referensmotorn. Ingen hel låtexport eller x87 ännu. Användaren hanterar merge.

## Verifiering

233 ordinarie och två separata tester passerade i release. Även fmt, Clippy, VM-prov och oberoende granskning klara. cargo run --release --locked -- --probe visar startpatchen med 399 byte kod, djup 8, 27 typade platser och 8 byte slumpminne per voice. 24000 stereosamples och rösttal matchar referensen, release 12000 samples vid 48000 Hz.

## Nästa steg vid ”fortsätt”

Kontrollera om stack-ADSR är mergad i master. Fortsätt fas 8 med arrayer och loopar i stackspelaren för bland annat delay. Beakta stackdjup och separat arrayminne. Packning och normalisering följer.
