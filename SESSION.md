# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 8e2f377 innehåller PR #31. Grenen feature/stack-osc kör oförändrad osc.dsp med random() i stackspelaren. Ingen hel låtexport eller x87 ännu. Användaren hanterar merge.

## Verifiering

218 ordinarie och två separata tester passerade i release. Även fmt, Clippy, VM-prov och oberoende granskning klara. cargo run --release --locked -- --probe visar OSC 121 byte, djup 4, 11 floatplatser och 8 byte slumpminne per voice. Sinus och såg matchar referensen över 4096 samples.

## Nästa steg vid ”fortsätt”

Kontrollera om stack-OSC är mergad i master. Fortsätt fas 8 med grafkopplingar för OSC, SVF och Output. Jämför hela signalvägen med referensmotorn. Heltal, funktioner och aout för ADSR återstår.
