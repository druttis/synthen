# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 857bd5e innehåller PR #29. Grenen feature/stack-out har första stackspelaren i src/stack. Kör cargo run --release -- --probe för jämförelse med referens-VM. Storlek avser enbart bytekod inklusive END. Ingen hel låtexport eller x87 ännu. Användaren hanterar merge.

## Verifiering

205 ordinarie och två separata tester passerade i release. Även fmt, Clippy, VM-prov och oberoende granskning klara. THRU, MONO och ECHO tar 7, 9 respektive 27 byte och matchar 640 stereosamples var.

## Nästa steg vid ”fortsätt”

Kontrollera om stackspelaren är mergad i master. Fortsätt fas 8 med villkor och jämförelser för SVF, sedan random() för OSC, grafkopplingar samt heltal, funktioner och aout för ADSR. Jämför mot referensmotorn enligt §8.
