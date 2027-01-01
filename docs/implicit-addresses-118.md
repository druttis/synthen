# Implicita adresser i patchströmmen

## Metod

Samma lokala Fluxerator-shared.json, NASM, Win32-värd, Crinkler 3.0b och
kommandorad som [§114](export-114.md). Låten är 44 100 Hz med OFF 255.
Jämför med [§117](byte-layout-117.md). Måtten är byte. Kod, data och BSS
kommer från låtens COFF-objekt. EXE inkluderar hela spelaren med WinMM.

| Layout | Maskinkod | Initierade data | BSS | Patchström | Packad EXE |
|---|---:|---:|---:|---:|---:|
| §117 | 2302 | 3663 | 14339032 | 1446 | 3335 |
| §118 | 2282 | 3610 | 14338820 | 1393 | 3208 |

Räknat på lagrade anrop i de 15 patcharna, inklusive END, står opkoder
för 286 byte i båda fallen. Resterande 1160 respektive 1107 byte är
operander. Klassificera efter rutinens användning av varje kolumn.
Räkna alla upprepade läsningar av en kolumn som en enda lagrad byte
per anrop. Här avser adress en skalär slot eller bas i röstminnet.
Delaytabellens index och antal är reglage.

| Byte i patchströmmen | §117 | §118 |
|---|---:|---:|
| Opkoder, inklusive 45 FSTO med inbakad adress | 286 | 286 |
| Skriptadresser | 336 | 283 |
| VM-adresser, FLD och ACTIVE | 17 + 20 | 17 + 20 |
| Flaggfält och ACTIVE-räknare | 206 | 206 |
| Övriga parametrar | 581 | 581 |
| Totalt | 1446 | 1393 |

| Skript | Anrop | Adressbyte före | Efter |
|---|---:|---:|---:|
| FST | 31 | 93 | 93 |
| FOP | 31 | 31 | 31 |
| DLL | 25 | 25 | 25 |
| VCO | 24 | 48 | 24 |
| ENV | 20 | 40 | 20 |
| VCF | 20 | 40 | 60 |
| OUT | 15 | 15 | 0 |
| PAN | 14 | 42 | 28 |
| FLD | 2 | 2 | 2 |

## Vad som fungerade

1. Samla varje skriptdefinitions läsningar, skrivningar och loopräknare
   per instruktionsposition. En kolumn som använder olika slotar inom en
   patch ger ingen gemensam prioritet. En bevisat onåbar läsning ställer
   inget krav. Prioritera kolumner som omfattar flest olika patchar.
2. Flytta hela block tillsammans, inklusive redan placerad modulation.
   Behåll ordningen inom blocken och mellan övriga slotar. En enda
   permutation styr adresser, aktivitet, signaler och startvärden.
   Antalet slotar och arrayernas start ändras inte. x87-generatorn
   kontrollerar faktiska adresser och avstånd över alla anrop på nytt.
   VCO kan läsa samma aktiveringsslot direkt i alla patchar. VCF behöver
   i gengäld en extra kolumn.
3. När ingen av de sammanslagna användningarna av en adress kan nås i
   ett anrop, fyll den oanvända positionen med kolumnens lägsta levande
   adress. Behåll ordinarie väg om det bryter en billigare relativ
   adressering. Exempelvis använder FOP nu bara två olika adressvärden
   för 31 anrop. Det kostar inga extra avkodningsinstruktioner.

En extra FAST-länkning prövas för den kompakta Extended-spelaren, efter
tidigare alternativ och inom taket 48. Den nya layouten räknar om
sektionsgränser och prövar samma inbakade FSTO som §106. Inga ändringar i
skyddad VM-kod. BSS minskar med 212 byte när normaliseringsspegeln
krymper med 53 ord. Ingen ny syntax eller ändring av snabbexporten.

## Försök och verifiering

Tidiga försök att flytta enskilda slotar gav bland annat 3309 byte,
men en annan ordning nådde 3713 när relativa grupper föll isär.
Flytt av hela block gav 3239. En separat ASM-kopia med förenklade
oanvända FOP-adresser gav 3216. Den allmänna lösningen gav 3208.

I två fristående storleksprov fick både FSTO och FLD ett eget
opkodsintervall. Det tog bort 17 operandbyte. Med §117 ökade EXE från
3335 till 3338 och med §118 minskade den från 3208 till 3206.
Den kodningen ingår inte i exportern. Den kräver plats för båda
intervallen och har inte helrenderats.

Vinnaren `vm-math-legacy-mono-address-dec-inline-ret+data-FAST-64-1000`
återbyggdes med /REPORT till byteidentisk EXE. Crinkler uppskattar
patchströmmen till 785,3 packade byte mot 918,3 tidigare. Kostnaden för
kodsektionerna stiger från 1568,4 till 1575,5 trots mindre maskinkod.
Det förklarar varför den faktiska vinsten blev 127 byte.
De två största skriptrutinerna är DLL med cirka 261 och VCO med 197.

Packaren byggde 180 filer utan byggfel och helrenderade referens och
vinnare enligt §94. Övriga 178 ljudtestades inte. Samma spelarkod
länkades också separat med HASHTRIES 25, HASHSIZE 64 och ORDERTRIES
2000. FAST gav 3204, SLOW och VERYSLOW gav båda 3197 byte.
Detta är länkprov utanför standardsökningen. Ingen spelare startades
för uppspelning. Mätbygget använde opt-level 0 för Rust-paketet.
Ordinarie release gav identisk snabbexport av låten och startpatchen.
