# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid b2e197a innehåller PR #30. Grenen feature/stack-svf kör oförändrad svf.dsp via Patch::compile_node i stackspelaren. Ingen hel låtexport eller x87 ännu. Användaren hanterar merge.

## Verifiering

212 ordinarie och två separata tester passerade i release. Även fmt, Clippy, VM-prov och oberoende granskning klara. cargo run --release --locked -- --probe visar SVF 195 byte, djup 5 och 13 minnesplatser. Alla fyra lägen matchar 2560 samples. Öppen debugapp kan låsa exe-filen på Windows.

## Nästa steg vid ”fortsätt”

Kontrollera om stack-SVF är mergad i master. Fortsätt fas 8 med random() för OSC och reproducerbar jämförelse med referensmotorn. Grafkopplingar samt heltal, funktioner och aout för ADSR återstår.
