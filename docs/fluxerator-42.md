# Fluxerator – fas 42

## Förstudie med experimentell import

På `9b77c0a` gav en loop för åtta reverbtappar 343 byte mindre packad EXE. Sammanförda oscillatorer och filter ökade storleken i båda jämförelserna. Ordinarie importör är oförändrad.

| Import | Unika DSP-källor | EXE med Crinkler | Bygge / ljudkontroll, s |
|---|---:|---:|---:|
| [Kontroll från fas 41](fluxerator-41.md) | 33 | 6 533 B | 16,28 / 212,58 |
| Gemensamma VCO och VCF | 25 | 6 647 B | 16,67 / 191,83 |
| Loopad reverb | 32 | 6 190 B | 14,23 / 261,62 |
| Båda | 24 | 6 299 B | 14,37 / 265,25 |

Samma exportör med `--pack-exe` och `--size-budget 0`. Körningarna överlappade, så tiderna visar arbetskostnaden ungefärligt. Alla tre experimentens referensrenderingar matchade fas 41 över 5 968 421 stereosamples. Packaren verifierade varje vinnare mot respektive rendering. Kandidaten på 6 153 B med utökad precision avvisades för avvikande PCM. Ljudjämförelsen gäller Synthen. Ljudlikhet mot originalspelaren i 4klang har inte fastställts.

## Statisk kod före packning

Jämförelsen gäller 4klangs låtspecifika bygge och Synthens experiment med enbart reverbloopen (`compact-byte`). I experimentet ersattes åtta utrullade tappar med en loop i samma ordning, separata index och dämpningstillstånd, en gemensam buffert med steg 1 642 och individuella längder. De två längdserierna skiljer 24 samples per tapp. Det var ett låtspecifikt försök. Använd ordinarie import som fortsatt kontroll.

| Familj | 4klang instruktioner | Synthen instruktioner | 4klang byte | Synthen byte | Avrundningspar i Synthen | Upprepade instruktioner i Synthen |
|---|---:|---:|---:|---:|---:|---:|
| ENV | 46 | 1 162 | 116 | 2 950 | 57 | 601 |
| VCO | 90 | 927 | 234 | 2 459 | 133 | 268 |
| VCF | 40 | 430 | 108 | 1 243 | 40 | 129 |
| DLL inklusive reverb | 72 | 885 | 199 | 2 277 | 34 | 405 |
| Totalt | 248 | 3 404 | 657 | 8 929 | 264 | 1 403 |

### Mätmetod och begränsningar

Assemblera med NASM `-f win32` och disassemblera motsvarande COFF-intervall med NDISASM `-b 32`. För 4klang räknas sektionerna `.g4kcod` med suffix a för ENV, b/p/t/s för VCO inklusive vågformer, c för VCF och f för DLL. I Synthen följs opkodernas hopptabell till varje nods start och fram till nästa nodstart. Alla interna alternativ ingår. Gemensamma hjälprutiner och huvudtolken ligger utanför urvalet. Arbetsfördelningen mellan noder och hjälprutiner skiljer sig. Antalen mäter lagrad kod före länkning, varken exekverade instruktioner per sample eller möjlig besparing efter Crinkler.

ENV Main ensam omfattar 1 831 byte med sju alternativa fortsättningar. Börja därför med ENV. Ett avrundningspar är direkt följande `fstp dword [ebx]` och `fld dword [ebx]`, totalt 1 056 byte för alla par. En lagring kan krävas för korrekt precision.

För upprepningar jämfördes glidande fönster med åtta instruktioners objektbyte inom samma familj, separat för DLL och reverb. Varje instruktionsposition i senare träffar räknades en gång. Relokeringar och registerberoenden kan hindra delning. Upprepningar och avrundningspar kan överlappa.

## Fas 42 – ordinarie import

Kontrollen är [fas 41](fluxerator-41.md) på `7f50d8d`. Samtliga försök här använder samma ordinarie import med 14 spår, en röst per spår och 44 100 Hz. Ingen ändring av låt eller importör. Kontrollens EXE gav samma SHA256 som i fas 41. Den tidigare reverbloopen på 6 190 byte ingår inte.

### Statisk kod

Varje cell anger instruktioner / byte. Samma COFF-metod som ovan, med nodernas sista intervall avslutat vid `kernel_0`. Delade rutiner räknas en gång från `kernel_0` till `seq_send`. Totalsumman innehåller även övriga noder. En minskning i en enskild kolumn kan alltså bero på att kod flyttats. BSS avser hela låtobjektets oinitialiserade sektion före länkning, exklusive uppspelningsvärden och dess PCM-buffert.

| Försök | ENV | VCO | VCF | DLL | Delade rutiner | Alla noder inkl. rutiner | BSS, byte |
|---|---:|---:|---:|---:|---:|---:|---:|
| Kontroll | 1 170 / 2 924 | 605 / 1 662 | 333 / 930 | 418 / 1 331 | 733 / 1 763 | 3 698 / 9 952 | 5 470 151 |
| 42.1 Bredare delning | 349 / 1 122 | 378 / 1 140 | 235 / 696 | 292 / 1 031 | 1 682 / 4 057 | 3 270 / 9 173 | 5 470 151 |
| 42.2 Relativ bas | 1 168 / 2 917 | 605 / 1 662 | 327 / 915 | 418 / 1 331 | 733 / 1 763 | 3 690 / 9 930 | 5 470 151 |
| 42.3 SWAP | 1 170 / 2 892 | 597 / 1 630 | 282 / 771 | 856 / 2 581 | 780 / 1 881 | 4 155 / 11 168 | 5 469 983 |
| 42.3 Relativ bas + SWAP | 1 168 / 2 885 | 597 / 1 630 | 276 / 756 | 856 / 2 581 | 780 / 1 881 | 4 147 / 11 146 | 5 469 983 |
| 42.4 Behållen produkt | 1 168 / 2 917 | 589 / 1 618 | 350 / 986 | 402 / 1 299 | 664 / 1 603 | 3 600 / 9 741 | 5 470 151 |
| 42.4 Relativ bas + bevarad avrundning | 1 154 / 2 889 | 586 / 1 612 | 316 / 895 | 408 / 1 311 | 709 / 1 711 | 3 606 / 9 748 | 5 470 151 |

Bredare delning omfattar slutna villkor, min/max, tillståndsövergångar och utvalda hjälpanrop. Den sparade 779 byte före packning men kostade 294 byte efter packning. Relativ adressering använder ett index för två bevisat intilliggande tillstånd vid gemensam nollställning. En eventuell normaliserad parameter flyttas med strömmen. Patchdata gick från 2 204 till 2 182 byte utan utfyllnad. SWAP ökade antalet stackkopplingar från 93 till 135 och minskade BSS med 168 byte, men särskilt DLL-koden växte.

### Packad storlek och ljud

Bygg enskilda kandidater med `--export-variants Fluxerator.json UT --dsp` och [verktygen från fas 37](fluxerator-37.md). Försöket med behållen produkt finns enbart i packarens sökning. Tiderna nedan är väggtid i sekunder för ett separat NASM- och Crinklerbygge respektive dubbelrendering med `tools/render-pcm.ps1` inklusive filskrivning. Parallella byggen och tester belastade maskinen. Tiderna ska därför inte användas för att rangordna renderarnas hastighet.

| Delsteg | Kandidat | EXE, byte | Bygge, s | Kontroll, s | PCM |
|---|---|---:|---:|---:|---|
| 42.1 | `dsp-direct-routines` | 6 827 | 0,17 | 322,56 | Identisk |
| 42.2 | `dsp-direct-kernels-relative` | 6 501 | 0,35 | 360,93 | Identisk |
| 42.3 | `dsp-swap-kernels` | 6 701 | 0,24 | 280,19 | Identisk |
| 42.3 | `dsp-swap-kernels-relative` | 6 671 | 0,32 | 351,27 | Identisk |
| 42.4 | `dsp-direct-product` | 6 466 | 0,25 | 291,84 | Avvisad |
| 42.4 | `dsp-direct-kernels-relative-round` | 6 509 | 1,90 | 365,49 | Identisk |

För varje rad jämfördes alla 47 747 368 byte med [referensen från fas 41](fluxerator-41.md). Första skillnaden när multiplikationens resultat låg kvar i ST0 inför addition eller subtraktion var stereosample 159 160 räknat från noll. Produkten kan påverka ett senare gränsvärde även när skillnaden är liten. Ett separat test använder 4 097² precis mellan två float32-värden och följer effekten i en återkoppling.

### 42.5 – Automatiskt val

Med `--pack-exe` och `--size-budget 0` vann `dsp-direct-kernels-relative` med 6 501 byte, 32 byte mindre än fas 41 (0,49 %). Statisk kod och BSS är samma som för 42.2. Till 4 096 byte återstår 2 405 byte. Både ASM och EXE var identiska med det separata bygget för 42.2. EXE SHA256 är `EE10C9D07057837DBB1B4F6BA6F3D9B1B4A209B96D6B154E926BA45442D703CD`.

Sökningen byggde 104 filer utan byggfel. Packaren renderade den specialiserade referensen, avvisade den behållna produkten för avvikande PCM och godkände nästa kandidat. Övriga 101 filer storleksmättes utan rendering i den automatiska sökningen. SWAP med ursprunglig, fallande respektive stigande opkodfrekvens gav 7 059, 7 052 och 7 066 byte före övriga optimeringar.

Byggtid 149,20 s, ljudkontroll 363,70 s och totalt 513,86 s. Första bygget fördröjdes under samtidig kompilering och tester. Totalen är därför inte ett jämförbart hastighetsmått mot fas 41. Den extra ljudkontrollen av produkten tog 120,4 s i denna körning.
