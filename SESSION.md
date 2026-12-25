# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid c7db19c innehåller PR #19. Grenen feature/dsp-voices har [OSC och ADSR](docs/osc-adsr.png). float, int, arrayer och out bevaras per voice. Äldre kod som förväntar noll per sample behöver explicit nollställning. state stöds fortfarande. Äldre fabriksnoder migreras i model/legacy.rs. ADSR-koden finns i model/adsr.dsp och som testat exempel i docs/dsp.md. Användaren hanterar merge.

## Verifiering

137 ordinarie tester passerade med cargo test --release --locked. Båda separata testerna long_release och native_window_resizes passerade. Även fmt, Clippy, VM-prov, oberoende granskning och visuell kontroll av skärmbufferten är klara. Ingen manuell lyssning.

## Nästa steg vid ”fortsätt”

Kontrollera om DSP-grenen är mergad i master och utgå från senaste integrerade kod. Fortsätt med patchpool och individuellt patchval per spår. Flera spår ska kunna dela en patch men ha egna voices. Bevara inläsning av äldre låtar.
