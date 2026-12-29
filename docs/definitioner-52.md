# En rutin per DSP-definition

## Vad exportören gör

Projektets typ-ID följer med till kompilatorn i grafens körordning. Saknas ID används normaliserad DSP enligt §5. Instanserna behåller reglage, adresser och kabeldragning separat. Skilda redigeringstyper kan fortfarande dela identisk kompilerad kod enligt §29. En och samma typ får aldrig förgrenas till olika specialiserade kopior.

Den tidigare patchkompileringen finns kvar för fristående användning och för att avgöra om låten behöver en gemensam slumpsekvens. För låtexport sparas också grafen före vikning. Då kan kompilatorn, när alla patchar är kända, ta reda på vilka grenar som används någonstans. Den förenar levande operationer över instanserna och följer beroenden tillbaka till respektive producent. Gemensamma värden viks. Olika reglage kan ge olika operandvärden för samma maskinkod. En multiplikation med noll måste fortfarande bevara en observerbar slumpläsning och eventuellt tecken på noll.

Ingångssummor och kopior för återkoppling körs före nodrutinen. Namngivna FX-ingångar kan ha olika adresser. En röst kan mata in ramvärden i en rutin som även används av en spårlokal Global. Där stacklänkar skulle kräva olika instruktionsföljder prövas minnesbindningar i stället. Exportören kontrollerar att varje definition slutligen har en enda rutin. Direktkompilering som skulle kopiera en sådan rutin vid flera anrop väljs bort.

## Maskinkod och data utan Crinkler

Mätningen använder originalets 4klang.asm och 4klang.inc med USE_SECTIONS, [fas 51](operander-51.md) och ny generering från samma lokala Fluxerator-49.json. Inga låtfiler ingår i Git. Den nya jämförelsevarianten är `operands-frequency.asm` från `--export-variants SONG.json DIR --byte-pool --opcode-orders`. Den följer föregående mätning med kompakt operandlagring och frekvensordnade opkoder. Raden Snabb ASM kommer från `--export-asm`.

| Version | x86-instruktioner | Instruktionsbyte | Databyte | Totalt |
|---|---:|---:|---:|---:|
| Original 4klang | 548 | 1 434 | 3 097 | 4 531 |
| Synthen §51 | 4 043 | 11 442 | 3 939 | 15 381 |
| Synthen §52 Snabb ASM | 1 425 | 4 034 | 6 262 | 10 296 |
| Synthen §52 med kompakta operander | 1 418 | 4 111 | 4 663 | 8 774 |

NASM 3.02 kördes med `-Werror -w-label-orphan -f win32` och listfil för varje låt utan uppspelningsvärd. Originalet har etiketter utan kolon. Summera sektionslängder för kod och initialiserade data i Win32-COFF. Räkna bort BSS, symboler, relokeringstabeller och filhuvuden. Flytta data i kodsektioner till datakolumnen innan instruktionsintervallen räknas med NDISASM i 32-bitarsläge. I dessa Synthen-filer är det 14 byte konstanter och 52 byte hopptabell. Originalet har allt sådant i datasektioner. Instruktionsantalet mäter lagrad kod, inte körningar per sample.

| Nod | Instanser | Rutinkroppar §51 → §52 | Original, byte | §51, byte | §52 med kompakta operander, byte |
|---|---:|---:|---:|---:|---:|
| ENV | 20 | 8 → 1 | 116 | 2 831 | 535 |
| VCO | 24 | 12 → 1 | 234 | 4 459 | 727 |
| VCF | 20 | 6 → 1 | 108 | 1 054 | 283 |
| DLL | 25 | 1 → 1 | 199 | 884 | 888 |

Rutinmåtten följer [metoden i §42](fluxerator-42.md) med gemensamma hjälprutiner utanför noden. Alla 51 genererade ASM-varianter i denna körning hade 11 nodingångar och noll instansspecifika kodsvansar.

Maskinkoden minskade med 7 331 byte. Data ökade med 724 byte. I patchströmmen steg storleken från 1 433 till 2 281 byte. Exempelvis tar VCO nu 17 operandbyte per anrop även för enklare instanser. Antalet stacklänkar gick från 36 till noll i denna låt. Kompilatorn föll tillbaka på minne för att hålla samma rutin för alla instanser. Med kompakta operander återstår 2 677 byte extra maskinkod och 1 566 byte extra data mot originalet. Möjliga fortsatta undersökningar är hur en gemensam rutin kan använda färre adressoperander och vilka avrundningar som kan undvikas.

## Ljudkontroll

Win32-testvärden i `tools/render-pcm.ps1` gav bitidentisk stereo mot §51 för både Snabb ASM och jämförelsevarianten av Fluxerator (47 747 368 byte, SHA-256 `0e3af667675b3b48617a0a7115667ec682b0a22d4f5a93475751995594ad70ad`). För Beacon gav Snabb ASM samma 23 040 000 PCM-byte före och efter ändringen. Den slutliga kompilatorns tre ASM-filer jämfördes byte för byte med de renderade filerna. Ljudreferensen är Synthens tidigare export. Ingen ny packad storlek eller manuell WinMM-uppspelning har mätts.
