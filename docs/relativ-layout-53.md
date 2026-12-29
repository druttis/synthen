# Fast relativ minneslayout per DSP-definition

Fluxerator med kompakta operander krympte från 8 774 till 8 528 byte (2,8 %). Vinsten är 72 byte maskinkod och 174 byte adressoperander. Mot 4klang återstår 2 605 byte extra kod och 1 392 byte extra data. Alla 51 genererade varianter har fortfarande 11 nodrutiner och inga instansspecifika kodsvansar.

## Adressering

Kompilatorn sparar vilka platser som hör till varje instans i definitionens bindningsordning. Vid export läggs privata variabler och temporärer före signalutgångarna så att en utgång som skickas direkt på stacken kan utgå utan att flytta räknare och tillstånd inom blocket. Övriga platser, däribland summeringar och kopior för återkoppling, placeras efter blocken. Samma omordning gäller för startvärden, läsningar, skrivningar, loopräknare, ACTIVE och Global. Arrayernas ordning och antalet levande platser ändras inte.

För varje gemensam rutin jämför exportören hur adresserna varierar mellan samtliga anrop. Platser som flyttas lika långt kan använda en bas i EDX. Gruppen med flest olika adresser vinner. Vid lika antal prioriteras korta x86-offset och därefter många åtkomster direkt på basen. Fasta adresser behöver ingen operand. En ensam varierande adress behåller sin egen operand även om den läses många gånger. När en skrivning ibland går via stacken behåller den sin separata hantering.

## Mätning utan Crinkler

Samma lokala Fluxerator-49.json, 4klang-referens och [mätmetod som i fas 52](definitioner-52.md). Jämförelsevarianten är `operands-frequency.asm` från `--export-variants SONG.json DIR --byte-pool --opcode-orders`. Snabb ASM kommer från `--export-asm`. NASM med `-Werror -w-label-orphan -f win32` och listfil, därefter NDISASM i 32-bitarsläge. De 66 databyten i Synthens kodsektion för Fluxerator ingår i data. Totalt avser kod och initialiserade data utan värd, COFF-metadata eller BSS.

| Fluxerator | Instruktioner | Kodbyte | Databyte | Totalt | BSS |
|---|---:|---:|---:|---:|---:|
| Original 4klang | 548 | 1 434 | 3 097 | 4 531 | 271 466 084 |
| §51 | 4 043 | 11 442 | 3 939 | 15 381 | 5 979 220 |
| §52 Snabb ASM | 1 425 | 4 034 | 6 262 | 10 296 | 5 988 116 |
| §53 Snabb ASM | 1 410 | 3 962 | 6 088 | 10 050 | 5 987 420 |
| §52 kompakta operander | 1 418 | 4 111 | 4 663 | 8 774 | 5 984 268 |
| §53 kompakta operander | 1 403 | 4 039 | 4 489 | 8 528 | 5 983 572 |

| Patchström i byte | §52 | §53 | Därav adressoperander §52 → §53 |
|---|---:|---:|---:|
| Snabb ASM | 3 229 | 3 055 | 950 → 776 |
| Kompakta operander | 2 281 | 2 107 | 875 → 701 |

Adressmåttet räknar unika bytepositioner per anrop som läses från operandströmmen för adressering med ECX eller EDX. Upprepade läsningar av samma byte räknas en gång. Positionerna för adresser och övriga operander kontrollerades mot varje rutins förflyttning av ESI. De kompakta operanderna har fortfarande 480 normaliserade byte, 474 signerade heltalsbyte och 204 flyttalsbyte. BSS minskar med 696 byte eftersom normaliseringens spegel reserverar ett 32-bitarsord per byte i patchströmmen.

| Nod | Anrop | Adressbyte per anrop §52 → §53 | Sparade byte i patchströmmen |
|---|---:|---:|---:|
| ENV | 20 | 8 → 5 | 60 |
| FST | 31 | 3 → 2 | 31 |
| DLL | 25 | 3 → 2 | 25 |
| VCO | 24 | 7 → 6 | 24 |
| VCF | 20 | 5 → 4 | 20 |
| PAN | 14 | 3 → 2 | 14 |

Tabellen visar de ändrade noderna i jämförelsevarianten. Beacon med Snabb ASM ligger kvar på 1 345 byte kod, 1 405 byte data, 127 byte patchström och 480 byte BSS med sex rutiner.

Beacon har noll adressbyte i själva nodanropen i båda versionerna. Fasta adresser kan ändå ha flyttats. ACTIVE räknas separat från nodrutinerna.

## Verifiering

En egen DSP-definition anropas fyra gånger i två patchar med standardvärde, enkel kabel, summering och återkoppling. Den gemensamma rutinen adresserar sex skilda ord från samma bas. Win32-provet jämför åtta stereosamples bitvis för var och en av fyra exportkandidater. Enhetstester kontrollerar även flytt av negativ nolla, slot 255, upprepade läsningar och blandad stack- och minnesutgång.

Win32-rendering med `tools/render-pcm.ps1` gav bitidentisk stereo mot §52 vid direkt bytejämförelse. Båda Fluxerator-varianterna gav 47 747 368 byte vardera och Beacon gav 23 040 000 byte. Slutbyggets tre ASM-filer matchade de renderade filerna byte för byte. Referensen för ljudet är Synthens export i fas 52. Ingen manuell uppspelning eller Crinkler-mätning gjordes.
