# Synthen – överlämning

Läs [SPEC.md](./SPEC.md) och följ [AGENTS.md](./AGENTS.md). Kontrollera Git och GitHub igen vid sessionsstart.

## Lägesbild 2026-12-25

Master vid c5d28f8 innehåller PR #37. Grenen feature/modin tar även med användarens speccommit c723ef3. Användaren hanterar merge.

Modin fungerar i parser, platt patchdesigner, VM och stackspelare. Djupet är bipolärt i8 / 128, även med kablar. Utan kabel är signalen noll. F1-hjälpen har ett exempel. Valfri visningsskala är fortfarande ett förslag. Fabriksnoderna är oförändrade.

## Verifiering

236 ordinarie tester och två separata Windows-tester passerade i release. Även fmt, Clippy, --probe och oberoende granskning klara. Ingen manuell lyssning.

## Nästa steg vid ”fortsätt”

Kontrollera merge. Migrera SVF och OSC till separata grundparametrar och modin. Beakta äldre patchars absoluta kabelvärden och reglagegränser innan nya fabriksdefinitioner införs. Fortsätt med specialisering av hela grafen, döda parametrar och gemensam patchström före AGM-optimering för Crinkler.
