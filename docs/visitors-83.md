# Fas 83 – Skript, JIT och ASM

## Från skript till spelare

`dsp::Program` lagrar typade `ScriptNode` med referenser till tidigare värden. `BasicScriptVisitor` viker konstanta uttryck och tar bort oanvända beräkningar när programmet läggs till i grafen. Beräkningar med sidoeffekter behålls. Omodifierad definitionsidentitet kan fortfarande beräknas från skriptet.

I editorn bygger `ScriptToJitVisitor` Cranelift-IR och `CompileJitVisitor` kompilerar den. Exportens `ScriptToAsmVisitor` går via stackoperationer så att nodfamiljer kan specialiseras gemensamt innan x87-koden byggs. `export::templates::Builder` tar emot instruktioner från befintliga mallar, en rad i taget, och skapar noder vid generering. Den läser aldrig tillbaka en färdig spelare.

`export::compile_countdown` konstruerar en gemensam `AsmProgram`. Strömmarnas kommandon och bindningar finns kvar tills exportören vet vilka sekvenser som återanvänds. Då räknas användningarna, ID:n sätts och operandbredder och patchoffset beräknas. Snabb ASM använder samma spelare i F6 och CLI. `AsmWriterVisitor` skriver NASM efter passkedjan.

## Skydd och packning

`Frozen` omfattar dispatch, VM-rutiner, sequencer och övrig fast spelarkod. `SizeOnly` används för patchdata och `Full` för skriptkod. Ett pass får bara se ändringsbara block. Ändringar görs på en kopia. Passkedjan kontrollerar symboler, externa hopp, returer och storleksvillkor innan NASM assemblerar referensen och kandidaten. Tillfälliga markörer i kontrollobjekten används för att jämföra COFF-sektioner och mäta hoppbredder. Ett underkänt försök lämnar originalet intakt. Snabb ASM kör inga sådana försök och kräver därför ingen NASM-installation.

Packaren jämför CALL/RET-varianter med integrerad, tät eller blandad dispatch. Den prövar separata kommandon och operander när de ryms, samt separata datasektioner och olika länkinställningar. Utökad precision får endast påverka skriptkod. Kandidater måste klara ljudjämförelsen före publicering. Försök med inlining och delade svansar är begränsade till lokala sekvenser i skriptblock. Äldre textbaserade jämförelser finns kvar i diagnostikverktygen, bland annat `--export-variants` och `--size-variants`. De deltar inte i F6 eller CLI-packarens val.

## Fluxerator

Jämförelsen använder `Fluxerator/Fluxerator.json`, Snabb ASM med separata strömmar, NASM Win32, `tools/play.asm` och Crinkler 3.0b med INSTANT, HASHTRIES 1 och HASHSIZE 4. Kod och data är sektionerna i låtobjektet utan WinMM-värden. EXE inkluderar värden. BSS är reserverat minne.

| Version | .text | .data | .bss | EXE |
|---|---:|---:|---:|---:|
| Före, master 55d072f | 9 461 | 4 318 | 5 474 448 | 5 450 |
| Efter, fas 83 | 9 461 | 4 318 | 5 474 448 | 5 450 |

Båda ASM-filerna gav SHA-256 `567f3d00c9c6e86f626816b96898909ef6735bce2dfacc501499758e7b4812f5`. Samma spelare ljudverifierades i [fas 82](dec-82.md). Mätningen avser en bestämd layout. Den visar inte minsta möjliga packade storlek.
