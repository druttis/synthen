# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid 2eec708 innehåller PR #18 med redigerbar sekvens. Grenen feature/dsp-help lägger till F1 i Code. [DSP-referensen](docs/dsp.md) är gemensam för appen och GitHub. Envelope använder redan DSP-språket. Fabriksnoden är ännu inte direkt redigerbar. Exemplet kan kopieras till Code. Användaren hanterar merge.

## Verifiering

129 tester passerade med cargo test --release --locked. Ett separat Windows-test hoppades över. Alla sju exempel byggdes och Envelope jämfördes mot fabriksnoden. fmt, Clippy, oberoende granskning och visuell kontroll av skärmbufferten klara. Systemurklippet lämnades orört.

## Nästa steg vid ”fortsätt”

Kontrollera om hjälpgrenen är mergad i master och utgå från senaste integrerade kod. Fortsätt med patchpool och individuellt patchval per spår. Flera spår ska kunna dela en patch men ha egna voices. Bevara inläsning av äldre låtar.
