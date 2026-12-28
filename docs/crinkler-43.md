# Crinkler och Synthen – fas 43

Målet är att komma nära den packade storleken hos originalet för Fluxerator. Historiskt var det 2 603 byte. 4 096 byte är en milstolpe. Här används ordinarie Fluxerator.json via den sparade [exporten från fas 42](fluxerator-42.md). Den experimentella delay-importen på 6 190 byte ingår inte. Alla varianter byggs utanför editorn.

## 43.1 – Vad Crinkler räknar på

Granskad [källversion f74d964b](https://github.com/runestubbe/Crinkler/tree/f74d964b28635c4f0e7d72a08be71b1bed978371/source), lokal binär 3.0b. Följande gäller normal 4k-header och projektets flaggor. Sökvägarna är relativa till source.

* Crinkler/Crinkler.cpp och HeuristicHunkSorter.cpp bygger delar av länkade objekt. Start- och importkod, typ, alignment, storlek och innehåll påverkar placering. Relokeringar kan därför ändra även byte utanför ett ändrat kodblock. Valfri CallTransform normaliserar vissa relativa anrop och behöver återställningskod. Den är avstängd här.
* Compressor/Compressor.cpp anger elva fasta mask/viktexponent-par för INSTANT. FAST söker bland 256 masker med approximerade vikter, SLOW optimerar vikterna och VERYSLOW följer flera kandidater och prövar borttagning även efter en försämring. INSTANT hoppar över sökning efter sektionsordning och hashtabellstorlek. HASHTRIES:1 innebär alltså ingen sådan sökning i våra byggen.
* Compressor/ModelList.cpp, Model.cpp och CompressionStream.cpp sorterar stabilt efter exponent och kodar stegen mellan vikter. Varje modell börjar sin CRC32C med mask och kvarvarande viktbitar. Mata först in den påbörjade byten med en ledande etta framför redan lästa bitar. Mata sedan in valda tidigare byte, närmast först. Mask 80 hex väljer föregående byte, 01 det åttonde och 00 enbart prefixet. Bitar läses från mest signifikanta till minst signifikanta.
* HASHSIZE:4 ger 2 097 143 räknarpar. Kollisioner delar historik. För varje bit startar båda utfallen med 10 och får summan av respektive räknare gånger två upphöjt till modellens exponent. Bidraget fyrdubblas när minst en av parets räknare är noll. Efter prediktion ökas observerad räknare modulo 256 utan SATURATE. Den andra halveras om den är större än ett.
* Compressor/AritCode.cpp delar kodintervallet efter sannolikheterna och normaliserar det igen. Strömmen har en inledande etta. Kod och data har separata räknare men delar kodström och tidigare kontextbyte.

## 43.2 – Varför 4klang är mindre

Räkna data med NASM -E -f win32 på originalets 4klang.asm med tillhörande 4klang.inc. Summera db och dw i .g4kmuc1–5, utan tomma fält efter sista kommat. Mät Synthen på genererad ASM före länkning. Tabellen visar råa byte. Den fördelar inte den packade filens kostnad.

| Innehåll | 4klang | Synthen |
|---|---:|---:|
| Notblock | 61 × 16 = 976 | 62 × 16 = 992 |
| Sekvens | 14 × 75 = 1 050 | 14 × 75 = 1 050 |
| Kommandon inklusive avslut och styrning | 209 | 199 |
| Operander i patchström | 712 | 1 983 |
| ENV, VCO, VCF och DLL, statisk kod | 657 | 6 825 |

Därtill kommer bland annat 31 delaylängder à två byte i originalet och 69 fyrabytesliteraler i Synthen. Kodraden använder [mätningen av relativ bas](fluxerator-42.md) med 2 917 + 1 662 + 915 + 1 331 byte, exklusive gemensamma rutiner. Avgränsningen är ungefärlig eftersom rutiner delas olika.

Originalets 194 operationer använder elva typer och 15 avslut. Spelaren läser kommandon och parametrar med EBX och ESI, stegar arbetsminnet med nio ord per enhet, normaliserar byte med division med 128 och loopar delaytapparna. Se 4klang.asm omkring raderna 207–224, 910 och 1612–1625. Synthen har 33 nodtyper samt ACTIVE och END. Explicit adressering och exakta flyttalsvärden ger längre operander. Den största observerade råskillnaden finns i DSP-koden. Det går inte att räkna om den direkt till packade byte.

Originalet har 5 967 600 stereosamples och Synthen 5 968 421. Originalets storlek är en historisk jämförelse. PCM jämförs enbart inom Synthen.

## 43.3 – Modellens räckvidd

[Modellen](../examples/crinkler43/model.rs) summerar −log₂(p) för observerad bit. Den börjar med tom historik och egna räknare per sektion. Den använder maskerna och vikterna för INSTANT, med fristående avslutande del som approximation. Den utelämnar startbit, slutkodning och heltalsavrundning. Generatorn mäter NASM-objektets .text och .data före relokering, inklusive uppspelningsvärden. BSS, importer, PE-header, uppackare och länkarens ändringar ingår inte. Jämför framför allt differenser mot samma låts bas.

## 43.4–43.5 – Val av arkitektur

En ny direktkompilator skulle behöva duplicera DSP-operationer eller dela dem via anrop. En ny interpreter för hela DSP-språket skulle samtidigt ändra både rutiner och data. För att isolera kostnaden för representationen valdes två experiment med stabilt gränssnitt till DSP. Det första flyttar avkodningen till renderingsstarten. Det andra byter opkodnummer i både data och dispatch utan extra arbete vid körning.

[Generatorn](../examples/crinkler43/main.rs) läser exporterad NASM. Den gör en tabell över unika par av opkod och operandlängd. Samma opkod kan ha flera format. Fluxerator använder 52 format och Beacon åtta. Patcharnas startpositioner behålls.

* split separerar formatnummer från operander i läsordning.
* grouped samlar operandblock per format.
* columns lagrar först alla första byte inom ett format, sedan alla andra och så vidare.
* remap utgår från den ordinarie strömmen. Två svep provar parvisa byten av opkodnummer, högst 1 024 par per svep. Behåll endast strikt lägre modellkostnad för patchströmmen. END ligger kvar på noll. Flytta hopptabellens poster med samma permutation. Mät därefter hela objektet och EXE-filen.

De tre första bygger om strömmen i BSS inför varje rendering, före normalisering och utan nya operationer i sampleloopen. De behöver 2 182 respektive 139 extra byte plus eventuell alignment. Denna väg kan prova andra lagringsformat utan att ändra x87-precision, återkoppling eller rösthantering. Den löser inte storleken hos själva DSP-rutinerna.

## 43.6 – Reproduktion

Kör från projektroten i PowerShell 7 med NASM, Windows SDK x86, Rust och Crinkler. Använd en ny katalog med befintlig förälder. Använd bara betrodd ASM eftersom testvärden kör den genererade maskinkoden. De lokala låtarna krävs enbart för att upprepa dessa mätningar. En ny klon kan köra enhetstesterna utan låtar och externa packverktyg.

~~~powershell
cargo test --release --example crinkler43
./tools/compare-crinkler43.ps1 -Asm Fluxerator/Fluxerator-42.asm -Directory target/flux43 -Crinkler $crinkler
./tools/compare-crinkler43.ps1 -Asm Beacon/Beacon.asm -Directory target/beacon43 -Crinkler $crinkler
~~~

Sätt $crinkler till sökvägen för Crinkler.exe. Indata måste ha Synthens patchblock med db, namngivna OP-definitioner, direkt hopptabell och ordinarie renderingsprolog. Format med andra direktiv eller fler än 256 kombinationer av opkod och längd stöds inte. Skriptet bygger varje variant, dubbelrenderar med Win32-testvärden och jämför hela PCM-filen. Det rapporterar vinnaren i experimentkatalogen och skriver aldrig över källan. Editorns och CLI:ns ordinarie exportval är oförändrade.

### Modell mot packad fil

NASM 3.02, Crinkler 3.0b med /COMPMODE:INSTANT /HASHTRIES:1 /HASHSIZE:4 och Windows SDK 10.0.26100.0. Varje låt använder samma värd för alla sina varianter. Modellkolumnen är beräknad kostnad i byte. Felet gäller modellens uppskattade ändring minus verklig ändring, båda relativt samma bas.

| Låt | Variant | Modell | EXE | Ändring | Fel i ändring |
|---|---|---:|---:|---:|---:|
| Fluxerator | base | 5 965,90 | 6 501 | 0 | – |
| | remap | 5 944,02 | 6 473 | −28 | +6,12 |
| | columns | 6 052,59 | 6 600 | +99 | −12,31 |
| | grouped | 6 073,65 | 6 620 | +119 | −11,25 |
| | split | 6 105,00 | 6 633 | +132 | +7,10 |
| Beacon | base | 1 376,45 | 1 895 | 0 | – |
| | remap | 1 372,36 | 1 892 | −3 | −1,09 |
| | split | 1 413,28 | 1 934 | +39 | −2,17 |
| | grouped | 1 431,21 | 1 952 | +57 | −2,24 |
| | columns | 1 442,60 | 1 970 | +75 | −8,85 |

Modellen gav rätt ordning i båda fallen. Absolutfelet för filstorleken var 518,55–547,41 byte och medelabsolutfelet för de åtta ändringarna 6,39 byte. En objektbedömning tog omkring 28–30 ms för Fluxerator och 9–15 ms för Beacon i release. Tiderna omfattar inte NASM, länktid eller sökning. Sökningen prövade 1 122 respektive 42 parbyten. De tio byggena är ett litet urval, där remap dessutom valts med samma modell. Små vinster behöver alltid verifieras.

### Vad som ändrade kostnaden

Crinklers /REPORT på Fluxerator gav följande bytekostnader. Lägg till /REPORT:rapport.html vid samma länkning som i tools/build-song.ps1. Läs Code sections och Data sections. Summera underliggande patch_0–14 respektive packed_sizes, packed_ids, packed_ops och packed_args för delmängden patchdata. Kostnaderna är bråkdelar av byte och omfattar inte hela EXE-filens fasta delar.

| Variant | Kod | Data | Varav patchdata |
|---|---:|---:|---:|
| base | 3 976,59 | 2 176,71 | 1 464,88 |
| remap | 3 977,15 | 2 148,85 | 1 438,15 |
| columns | 4 071,71 | 2 180,65 | 1 457,13 |

Omnumreringen lämnade opackad kod och data på exakt 11 308 och 4 856 byte. Den flyttade 27 av 35 poster i Fluxerators tabell och sex av åtta i Beacon. Kolumnformatet sparade knappt åtta packade byte i patchdata men den totala kodkostnaden steg med cirka 95 byte. Även andra kodområden påverkas av ändrade adresser och kontexter.

Till 4 096 återstår 2 377 byte och till 2 603 återstår 3 870 byte. Bara koden i remap överstiger hela originalet med cirka 1 374 byte. Att fortsätta enbart med parametrar och opkodnummer kan därför inte nå målet med samma kodkostnad. Nästa mätbara fråga är hur mycket delade, parametriserade DSP-rutiner med implicita arbetsadresser kan minska koden när alla kostnader räknas in.

### Ljud och tid

Win32-testvärden kontrollerade ABI, minnesgränser och upprepad rendering. Jämförelsen gäller stereofloat32 från samma ASM som byggdes till EXE. Den omfattar inte uppspelning genom WinMM eller en inspelning av den packade filen. Fluxerators bas-EXE är byteidentisk med fas 42. Dess PCM är identisk med den sparade kontrollen från fas 41.

| Låt | Stereosamples | Bas, s | remap, s | EXE med remap |
|---|---:|---:|---:|---:|
| Fluxerator | 5 968 421 | 139,099 | 143,394 | 6 473 B |
| Beacon | 2 880 000 | 2,162 | 2,132 | 1 892 B |

Tabellen avser en separat mätning med QueryPerformanceCounter runt ett anrop till synthen_render. Bygg som i tools/render-pcm.ps1 med NASM-flaggorna -DTIME_RENDER -DSINGLE_RENDER för tests/support/render.asm. Läs först tre little-endian u64 från standardutmatningen, frekvens, start och slut. Dividera differensen med frekvensen och jämför alla återstående byte mot referensens PCM. Alla fyra jämförelser godkändes. Mätningarna överlappade en annan rendering. En körning per variant räcker inte för att avgöra om skillnaden är bestående.

Fluxerators vinnande EXE har SHA256 C29A3B2CCC94F402A77A1AA82276FD4884ABA63549D619E35F3C3B1E16B949E5. Referensens PCM har SHA256 4331D15AD3369E12960AC2E45977BB9FACE3F1CEDB6CF0366C54A4F773CC0CD1.

Alla fyra alternativ per låt matchade basens samtliga 47 747 368 respektive 23 040 000 PCM-byte. Dubbelrendering inklusive assemblering och testvärd tog följande antal sekunder. Samtidig kompilering och andra renderingar påverkade framför allt Fluxerator. Använd inte dessa väggtider för att rangordna hastighet.

| Låt | base | remap | split | grouped | columns |
|---|---:|---:|---:|---:|---:|
| Fluxerator | 304,79 | 386,12 | 288,04 | 298,55 | 398,78 |
| Beacon | 5,36 | 4,58 | 3,86 | 3,89 | 3,96 |
