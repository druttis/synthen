# Var kostar Fluxerator 663 byte mer?

Med samma Win32-värd och länkning blir Synthen **3 126 byte** och
4klang **2 463 byte**. De största skillnaderna finns i skriptens
maskinkod, patchströmmen och arbetet runt varje renderingsanrop.
För att nå 2 500 byte behövs 626 byte mindre i den färdiga filen.

| Länkad del | Råa byte Synthen / 4klang | Synthen, packat | 4klang, packat | Skillnad |
|---|---:|---:|---:|---:|
| Kod inklusive inbäddade värden | 2 562 / 1 860 | 1 514,63 | 1 099,52 | +415,10 |
| Initierade data | 3 622 / 3 163 | 1 257,26 | 1 014,39 | +242,87 |
| Ej fördelat av HTML-rapporten | | 354,11 | 349,09 | +5,02 |
| **Faktisk EXE** | | **3 126** | **2 463** | **+663** |
| Reserverat minne inklusive värd, utanför summan | 62 121 992 / 319 251 481 | | | |

Endast filstorlekarna är exakta packade storlekar. Bidragen nedan är
Crinklers uppskattningar för just dessa två byteföljder. Alla differenser
beräknas före avrundning. När en instruktion tas bort ändras också
sammanhanget för andra byte.

## Kod

| Område | Råa byte Synthen / 4klang | Synthen | 4klang | Skillnad |
|---|---:|---:|---:|---:|
| DSP inklusive funktionsspecifika hjälprutiner | 1 559 / 1 095 | 820,22 | 602,67 | +217,56 |
| Initiering, sequencer, rendering och anropsadapter | 438 / 266 | 359,03 | 191,54 | +167,50 |
| VMOP och dispatch | 141 / 68 | 85,59 | 55,02 | +30,57 |
| Värd, importkod och importstubbar | 415 / 415 | 242,97 | 242,34 | +0,63 |
| Gemensam matematik, inbäddade värden och utfyllnad | 9 / 16 | 6,82 | 7,97 | −1,15 |

Synthens startkod är 149 råa byte (120,73 packade). Där ingår
normaliseringsslingan med nollställning av ECX (36 / 32,31), kopiering
av literaler (15 / 11,68) och sex instruktioner för initialvärden
(50 / 33,00). Etiketten `.normalize` täcker även efterföljande kod.
Hela etikettens storlek vore därför missvisande. `render_section`
och `seq_render` står tillsammans för 238,31 packade byte.

4klang har andra gränser mellan start, sekvensering och rendering.
Här ingår adaptern (6,71), renderingsfunktionen, instrumentuppdatering
och röster i samma jämförelsepost. `go4kTransformValues` ligger i
dispatch och gör en del av det arbete som Synthen gör vid start.
4klangs hopptabell tillkommer i data med 27,85 byte. Med den inräknad
blir skillnaden för VMOP och dispatch **+2,72 byte**. Även gränsen
mellan VMOP och FOP skiljer sig mellan spelarna.

### Hela DSP-rutiner

| Rutin | Råa byte Synthen / 4klang | Synthen | 4klang | Skillnad |
|---|---:|---:|---:|---:|
| DLL | 333 / 199 | 206,66 | 113,99 | +92,67 |
| ENV | 298 / 131 | 121,78 | 74,71 | +47,06 |
| FST | 107 / 51 | 70,16 | 37,16 | +33,00 |
| OUT | 129 / 50 | 53,51 | 25,51 | +28,00 |
| FOP | 77 / 75 | 56,14 | 29,66 | +26,48 |
| PAN | 34 / 16 | 17,35 | 7,50 | +9,85 |
| VCF | 163 / 108 | 70,15 | 65,51 | +4,65 |
| VCO | 348 / 325 | 188,34 | 184,26 | +4,08 |
| FLD | 18 / 21 | 9,18 | 5,65 | +3,53 |
| FSTG | 17 / 70 | 9,99 | 23,78 | −13,79 |
| ACC | 35 / 49 | 16,96 | 34,95 | −17,98 |

I Synthen följer lokala etiketter med sin `CODE_*_node`. Testet vid
`*_skip` tillhör dispatch. DLL:s första etikett omfattar bara 89 av
333 byte. I 4klang omfattar DLL-sektionen 260 byte, varav en byte
utfyllnad efter RET och tio sexbyte långa Windows-stubbar.
VCO inkluderar tre vågformshjälpare, Waveshaper och FloatRandomNumber
som i den här låten bara används av VCO. ENV inkluderar ENVMap.
Power delas av ENV och VCO och räknas en gång under matematik.

### Vilka instruktioner förklarar skillnaden?

| DSP-kategori | Antal Synthen / 4klang | Synthen | 4klang | Skillnad |
|---|---:|---:|---:|---:|
| x87 med explicit minnesoperand | 223 / 98 | 342,97 | 181,06 | +161,91 |
| Heltal med explicit minnesoperand | 91 / 24 | 184,33 | 67,09 | +117,25 |
| Adressberäkning LEA | 5 / 1 | 6,02 | 5,24 | +0,78 |
| Hopp, anrop och returer | 75 / 93 | 114,10 | 119,16 | −5,06 |
| x87 utan explicit minnesoperand | 160 / 135 | 115,13 | 133,88 | −18,75 |
| Övrig heltalskod | 36 / 71 | 57,67 | 96,23 | −38,56 |

Detta är statiska förekomster. **314 mot 122** instruktioner har en
explicit minnesoperand. Skillnaden är 279,16 packade byte, delvis
uppvägd av billigare kod i andra kategorier. Inom DLL förklarar dessa
instruktioner 79,93 av 92,67 byte och inom ENV 43,93 av 47,06.

Enbart FLD och FSTP med minnesoperand står för 153 instruktioner och
223,54 byte mot 36 och 57,68. Båda byggena har **noll** direkt
intilliggande FSTP följt av FLD från samma skrivna adress i DSP.
Det behövs analys av vilka värden som används senare och vilka
minnesskrivningar som måste överleva nästa sample.

| Exempel ur Synthen | Adress | Råa byte | Uppskattat |
|---|---|---:|---:|
| `add dword [seq_fraction], 0xAF286BCB` | 00420869 | 10 | 10,28 |
| `mov dword [ebx+0xB4], 0x3F800000` | 00420100 | 10 | 7,13 |
| `imul eax, [ebx+0x40], 0x3E87` | 004203BC | 7 | 6,98 |
| `mov dword [ebx+0x1C4], 0xBEA80000` | 004200F1 | 10 | 6,96 |
| `add ebp, 0xE934` | 00420390 | 6 | 5,61 |
| `mov eax, [edi+eax*4+0x3A4B0]` | 004202C4 | 7 | 5,33 |
| `jb CODE_4K_DLL_node.at25` | 00420370 | 6 | 5,32 |

De fyra första är dyrast i hela Synthen. De övriga tre är dyrast i
DLL. Originalets dyraste instruktion är slumpgeneratorns IMUL på
00420281 (10 / 7,53). En överraskande byteföljd kan kosta mer än
sin råa längd i modellen.

## Data

| Område | Råa byte Synthen / 4klang | Synthen | 4klang | Skillnad |
|---|---:|---:|---:|---:|
| Opkoder | 286 / 209 | 136,35 | 69,77 | +66,58 |
| Operander inklusive adresser | 1 051 / 712 | 627,38 | 512,60 | +114,78 |
| Routing och konstanter | 113 / 40 | 86,41 | 25,12 | +61,29 |
| Pattern och sekvens | 2 040 / 2 023 | 309,90 | 286,03 | +23,87 |
| Delaytabell | 62 / 62 | 56,30 | 54,37 | +1,93 |
| Värd och importer | 69 / 69 | 40,72 | 38,65 | +2,06 |
| Hopptabell och utfyllnad | 1 / 48 | 0,21 | 27,85 | −27,64 |

Patchströmmen kostar **181,36 byte mer**. I Synthen ligger 185 skriptade
opkoder (74,98) och 101 VMOP inklusive slutmarkörer (61,37) blandade
med sina operander. 45 av opkoderna är `VMOP_FSTO+offset` med adress
i samma byte. De kostar tillsammans 41,36. Det förklarar varför en
jämförelse av bara opkodernas antal blir missvisande.

De största operandposterna är DLL (225 / 149,10), VCO (216 / 141,60),
VCF (120 / 90,93), FST (124 / 85,13) och ENV (160 / 84,46). För varje
fält kontrollerar verktyget att exporterad ASM ger samma byte som
den länkade rapporten och att fältet ryms inom rätt patch.
4klang har två separata strömmar. `go4k_synth_commands equ $-4`
pekar in i slutet av föregående sektion för ettbaserade opkoder.
De fyra bytena ingår i parametrarna och räknas bara där.

Länkaren lägger en nollbyte efter Synthens patchström. Den ligger
utanför de 1 337 patchbytena. I slutet av sekvensen hamnar två nollor
i Synthen och tre i 4klang utanför initierade data. Därför kan
länkade storlekar avvika från COFF-objektens.

## Föreslagen försöksordning

1. **Behåll kortlivade värden i register.** Börja med heltalsindex och
   x87-mellanresultat i genererad loopkod. Följ läsningar och skrivningar
   över flera instruktioner. Spara till minne där nästa varv, en annan
   gren eller nästa sample behöver värdet. Mät särskilt DLL och ENV och
   kontrollera registertryck, stackdjup och alias med syntetiska skript.
2. **Prova separata opkoder och operandkolumner.** Jämför dagens blandade
   patchström med en variant som samlar likartade byte. Mät även vad en
   extra pekare, avkodningen och ändrad registeranvändning kostar.
   Behåll en rutin per definition och skyddade VM-block.
3. **Pröva kompakt initiering.** Jämför inline-skrivningar med en
   gemensam slinga för glesa initialvärden. Mät literalpool och kopiering
   tillsammans. Bevara återstart, kontrollord och anropskontrakt.

Testa en förändring i taget och mät alltid hela filen med §94:s
renderingskontroll. Uppskattningarna för minnesoperander och rutiner
beskriver samma kod ur två perspektiv och får inte adderas.
Siffrorna ger svagt stöd för att börja med en ny dispatch eller VCO.

## Upprepa mätningen

Använd betrodda lokala filer för Fluxerator-shared (44 100 Hz, OFF 255)
och originalets `4klang.asm` och `4klang.inc` med USE_SECTIONS. Ange
sökvägen till Crinkler i `$env:SYNTHEN_TEST_CRINKLER`. Kör från
projektroten på Windows med en ny arbetskatalog.

```powershell
cargo build --locked --release --bin synthen
$dir = New-Item -ItemType Directory -Path target/analysis
$crinkler = $env:SYNTHEN_TEST_CRINKLER
./target/release/synthen.exe --pack-exe Fluxerator/Fluxerator-shared.json "$dir/winner.exe" --crinkler $crinkler --size-budget 24 --optimize-calls --outline
./tools/report-pair.ps1 -Asm "$dir/winner.asm" -Original C:/music/Fluxerator/src -Crinkler $crinkler -Directory "$dir/pair"
python -B tools/compare_crinkler.py "$dir/pair"
python -B -m unittest tools.test_crinkler_report tools.test_compare_crinkler
```

[Byggskriptet](../tools/report-pair.ps1) använder samma `tools/play.asm`,
NASM 3.02, Windows SDK 10.0.26100.0 um/x86 och Crinkler 3.0b för båda.
NASM körs med `-Werror -w-label-orphan -f win32` eftersom originalet har
etiketter utan kolon. Båda använder en OBJ, samma bibliotek i samma
ordning och FAST, HASHTRIES 1, HASHSIZE 64, ORDERTRIES 1000.
Originalet får [samma anropsadapter som förut](coff-sektioner.md).
Inga källfiler ändras. Anpassa sökvägen till originalet.

På master bf49cb1 byggdes 182 Synthen-kandidater. Referensen och den
minsta kandidaten helrenderades enligt §94. Vinnaren blev
`vm-cursor-mono-dec-inline-ret+data+data-FAST-64-1000`.
Rapportbyggena matchade både den nya vinnaren och respektive tidigare
EXE byte för byte. Originalet användes som storleksreferens.
SHA-256 för Synthen är
`5F25F7F015A439979FD7767DCEF11325B3F89D62373BE9D897B3B6607024A6F6`
och för 4klang
`A6B22764775A2130B6E52375C9ED7B4DCFC9D5D64C891C3D9C147313A14BC066`.

[Rapportläsaren](../tools/crinkler_report.py) läser HTML utan att
köra JavaScript. För intervallet [a, b) relativt kodbasen används
`(sizefill[b] - sizefill[a]) / (8 * BIT_PRECISION)`. Första värdet är
256 i båda rapporterna. Kostnader summeras som exakta bråk före visning.
Den ofördelade resten innehåller både filens övriga innehåll och
skillnaden mellan modell och verklig kompression. Loggen visar
2 813 respektive 2 150 faktiskt komprimerade byte. Utanför dessa
ligger exakt 313 byte i vardera filen.

[Jämförelsen](../tools/compare_crinkler.py) är avsedd för dessa två
layouter. Den skapar `synthen.csv` och `original.csv` i arbetskatalogen.
Varje rad innehåller del, grupp, symbol, virtuell adress, längd,
uppskattat byteantal och eventuell disassemblering. Filtrera på Code
och sortera på estimated_bytes. Av 910 respektive 679 rapporterade
kodrader är fem respektive en inbäddade värden eller utfyllnad.
`syn_scale`, `vm_down` och `vm_nearest` ser annars ut som bland annat
ADD och JG. Disassembleringen är linjär och visar ingen körfrekvens.
De syntetiska testerna kräver endast Python 3.10 eller senare.
