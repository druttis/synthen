# Stacktransport, anrop och separata strömmar

## Generera varianterna

Kör `synthen --export-variants SONG.json DIR --byte-pool --opcode-orders`. För `specialized` och, när den finns, `operands` läggs fyra alternativ till. Exempelvis använder `operands-split-relative-frequency.asm` två strömmar, 16-bitars hopptabell och vanligaste opkod först. Suffixet `-reverse` ger minst vanliga först. Utan ordningssuffix används ursprungsordningen.

| Variant | Hämtning | Tabell | Retur från nod |
|---|---|---|---|
| Grundvariant | Sammanflätad | Absolut | JMP |
| call | Sammanflätad | Absolut | RET |
| relative | Sammanflätad | Relativ | RET |
| split | Separat | Absolut | RET |
| split-relative | Separat | Relativ | RET |

Anropsslingan jämför med exportens OP_END innan den anropar noden. Vid utökade opkoder jämförs hela EAX. Returadressen går på CPU-stacken. x87-värden kan ligga kvar över anrop. Relativa tabeller innehåller avstånd från tabellens början i samma kodsektion. Exportören räknar en konservativ övre gräns före utskrift. Om avståndet kan bli större än 65 535 byte finns den absoluta varianten kvar. Grundvarianten finns kvar för snabbexport och packarens omplacering av kodsektioner. De nya anropsvarianterna är slutliga ASM-alternativ för variantexporten. Ingen ny Crinkler-sökning görs.

I split-varianterna ligger delade opkodföljder i `opcodes_data`. Varje operandföljd börjar med ett en- eller tvåbytesindex dit. ESI följer sedan operanderna. Opkodpositionen ligger på CPU-stacken, så EBP förblir tillgängligt för arrayer. Global och Voice har egna startpositioner. Opkoder, inklusive OP_END och ACTIVE, räknas om efter delning. Endast operanddelen med index behöver normaliseringsspegel. Utökade opkoder och konstanter som pekar in i den sammanflätade strömmen behåller sammanflätad hämtning.

## Signaler och modulation

Stackplaneraren jämför varje definitions anrop över låten. När en läsning kräver olika stackoperationer låses berörda signaler till minne och övriga stacklänkar prövas igen. Ett test med två producenter, multiplikation och vidare bearbetning samt en separat signalväg ger fem stacklänkar utan signaladresser. När den ena multiplikatoringången i en patch får sitt standardvärde behålls fyra länkar per patch.

För signaler i minne prövas en annan placering av samma ord. En producent kan skriva direkt intill mottagarens privata tillstånd. Alla instanser av mottagaren måste kunna använda samma läsposition. En okopplad ingång kan ha sitt eget startvärde på motsvarande plats. Flera läsande noder, bakåtgående kablar och delade Global-värden behåller sin bindning. Ingen extra kopiering eller ändring av summeringsordningen krävs. Variantens faktiska patchbyte efter delning avgör om flytten används. Lika storlek behåller den tidigare placeringen.

## Maskinkod och data utan Crinkler

Samma lokala Fluxerator-49.json och [mätmetod som i fas 53](relativ-layout-53.md). NASM Win32 utan uppspelningsvärd. Instruktioner är räknade med NDISASM. Konstanter och tabell i kodsektionen ingår i data. BSS anges separat. Fluxerators tabell har 13 poster, alltså 52 eller 26 byte. Alla rader för §54 utom snabbexporten använder kompakta operander och fallande frekvens.

| Fluxerator | Instruktioner | Kodbyte | Databyte | Totalt | Patchbyte | BSS |
|---|---:|---:|---:|---:|---:|---:|
| Original 4klang | 548 | 1 434 | 3 097 | 4 531 | – | 271 466 084 |
| §53 | 1 403 | 4 039 | 4 489 | 8 528 | 2 107 | 5 983 572 |
| §54 snabbexport | 1 403 | 3 937 | 5 907 | 9 844 | 2 874 | 5 986 696 |
| §54 grundvariant | 1 396 | 4 017 | 4 308 | 8 325 | 1 926 | 5 982 848 |
| call | 1 399 | 3 978 | 4 308 | 8 286 | 1 926 | 5 982 848 |
| **relative** | **1 401** | **3 986** | **4 282** | **8 268** | **1 926** | **5 982 848** |
| split | 1 404 | 3 997 | 4 313 | 8 310 | 1 931 | 5 982 052 |
| split-relative | 1 406 | 4 005 | 4 287 | 8 292 | 1 931 | 5 982 052 |

Flytten till mottagarnas arbetsminne sparar 181 byte i patchdata och 22 byte kod. CALL/RET sparar ytterligare 39 byte. Den relativa tabellen sparar 26 byte data och kostar 8 byte kod. Totalt minskar storleken med 260 byte (3,0 %) mot §53. Avståndet till originalet är 2 552 byte kod och 1 185 byte data.

| Adressbyte per anrop | §53 | §54 | Besparing över låten |
|---|---:|---:|---:|
| VCO | 6 | 2 | 96 |
| ENV | 5 | 2 | 60 |
| VCF | 4 | 2 | 40 |
| OUT | 3 | 1 | 30 |
| FLD | 2 | 1 | 2 |
| FST | 2 | 3 | −31 |
| PAN | 2 | 3 | −14 |
| ACC | 1 | 2 | −2 |

Räknat enligt §53 sjunker adressoperanderna från 701 till 520 byte. FOP ligger kvar på sex adressbyte per anrop. I Fluxerator blev det fortfarande noll stacklänkar. Bland annat ligger FOP:s signalläsningar i olika villkorsgrenar och kräver en säker minnesväg med nuvarande gemensamma rutin. Alla 75 Fluxerator-varianter har 11 nodrutiner utan instansspecifika kodsvansar.

Separata strömmar delar tio opkodbyte men kräver 15 startindex. De 204 lagrade opkodbytena tillsammans med 1 712 operandbyte och 15 index ger 1 931 byte. Det är 5 byte mer patchdata och 19 byte extra kod för att hålla isär läspositionerna. Normaliseringsspegeln krymper med 796 byte.

Beacon har sex rutiner och fem stacklänkar i den provade grundvarianten. Snabbexporten är 2 750 byte. Relativ tabell ger 1 334 byte kod och 1 389 byte data, sammanlagt 2 723 byte. Delning av opkodföljder minskar patchdata från 127 till 114 byte inklusive nio lagrade opkodbyte. Med separat hämtning och relativ tabell blir det 1 353 byte kod och 1 376 byte data, sammanlagt 2 729 byte. BSS är 480 byte i samtliga tre fall.

## Ljud och verifiering

NASM med `-Werror -w-label-orphan -f win32` accepterade 75 varianter av Fluxerator och 24 av Beacon. Win32-värden `tests/support/render.asm` kördes med `-DTIME_RENDER -DSINGLE_RENDER`. Varje komplett PCM-ström jämfördes byte för byte med §53. Grundvarianten, snabbexporten och alla fyra anropsvarianterna gav identisk stereo för respektive låt. Fluxerator omfattade 47 747 368 byte och Beacon 23 040 000 byte. Referens för ljud är Synthens tidigare export. Ingen manuell WinMM-uppspelning gjordes.

Ett separat Win32-prov kontrollerar att både startvärde och modulerande signal hamnar på rätt plats i två instanser. Ett annat följer Global och överlappande röster genom de fyra anropsvarianterna. Båda kör alla tre opkodordningar. När en signal i en patch har flera mottagare håller ett enhetstest motsvarande läsposition utanför mottagarens block även i en annan patch.

### Renderingstid

En uppmätt full rendering per variant med QueryPerformanceCounter runt renderingsanropet. Körningarna gjordes i följd efter avslutade byggen och tester. En tidigare serie som överlappade andra jobb gav 56,82–109,41 sekunder för Fluxerator. Använd därför tiderna som enskilda observationer. Skillnaderna räcker inte för att avgöra vilken variant som är snabbast.

| Låt | §53 | relative | split-relative |
|---|---:|---:|---:|
| Fluxerator | 44,893 s | 45,236 s | 45,367 s |
| Beacon | 0,793 s | 0,805 s | 0,792 s |

Slutbyggets två snabbexporter och samtliga 99 variantfiler matchade de uppmätta exporterna byte för byte.
