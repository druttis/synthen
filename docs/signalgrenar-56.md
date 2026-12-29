# Signaltransport genom villkor

## En rutin, olika läsningar

I [fas 55](selektorer-55.md) fick varje FOP-anrop en byte för grenvalet. Koden hade fortfarande plats för alla signaladresser samtidigt. En instans som bara använde en del av ingångarna kunde därför hindra kortare adresser i en annan gren.

Exportören följer nu kontrollflödet för varje instans. En heltals- eller flyttalskonstant direkt före ett villkorligt hopp bestämmer vägen om inget annat hopp kan gå direkt till villkoret. Analysen följer båda vägarna för okända villkor och återbesöker inga redan nådda instruktioner. Både positiv och negativ flyttalsnolla väljer nollgrenen.

### Adresser

Om alla anrop som faktiskt når en instruktion har samma adress kan den stå direkt i instruktionen. För övriga adresser får två bindningar dela operandbyte om varje anrop som behöver båda har samma adress på båda ställena. Exportören räknar även in den relativa arbetsbasen i jämförelsen. Den prioriterar färre adressbyte och vid lika antal färre indexerade minnesoperationer. Antalet operandbyte är fortfarande konstant för rutinen.

### x87

För Float32 prövar kompilatorn att planera stacken på den enda bevisade vägen genom en nod. Den kontrollerar stackdjup och balans med samma regler som för raka uttryck. Ett värde som används som höger operand kan ligga under vänster operand tills `fxch st1` återställer ordningen. Hopp och tester ligger kvar i den gemensamma rutinen.

Planen används bara om den ger fler länkar än den vanliga planeringen. Samma instruktion måste fungera för alla anrop som når den. Om ett anrop aldrig når instruktionen behöver det inte styra valet. Vid konflikt låses berörda signaler till minne och planeringen körs om. Noder med nåbara dynamiska villkor eller loopar behåller den vanliga stackanalysen. Extended behåller tidigare avrundningspunkter.

## Reproducera

Kör `synthen --export-variants SONG.json DIR --byte-pool --opcode-orders` för Fluxerator och utelämna `--byte-pool` för Beacon. Använd samma lokala låtfiler och [mätmetod som i fas 55](selektorer-55.md). Storlekarna avser assemblerade Win32-objekt utan uppspelningsvärd och Crinkler. Data inkluderar konstanter och tabeller i kodsektionen. Patchdata ingår i data. BSS redovisas separat.

## Fluxerator

| Variant | Instruktioner | Kod | Data | Totalt | Patchdata | BSS | Stacklänkar |
|---|---:|---:|---:|---:|---:|---:|---:|
| Original 4klang | 548 | 1 434 | 3 097 | 4 531 | – | 271 466 084 | – |
| §55 operands-relative-frequency | 1 305 | 3 812 | 4 050 | 7 862 | 1 694 | 5 981 920 | 0 |
| §56 snabbexport | 1 296 | 3 736 | 5 609 | 9 345 | 2 576 | 5 985 504 | 1 |
| §56 operands-frequency | 1 289 | 3 816 | 4 010 | 7 826 | 1 628 | 5 981 656 | 1 |
| §56 operands-relative-frequency | 1 294 | 3 785 | 3 984 | **7 769** | 1 628 | 5 981 656 | 1 |
| §56 operands-split-relative-frequency | 1 299 | 3 804 | 3 989 | 7 793 | 1 633 | 5 980 860 | 1 |

Med samma relativa opkodtabell minskar kod och data med 93 byte (1,18 %). Avståndet till originalet är 2 351 byte kod och 887 byte data, sammanlagt 3 238 byte.

| Rutin | Anrop | Kod inkl. RET §55 → §56 | Adressbyte per anrop §55 → §56 | Sparad data |
|---|---:|---:|---:|---:|
| FOP | 31 | 186 → 176 | 6 → 4 | 62 |
| ACC | 2 | 63 → 46 | 2 → 0 | 4 |

Båda rutinerna har dessutom kvar sin selektor på en byte. I FX-patchen lämnar ACC nu ett värde på stacken genom returen till interpretern. FOP läser en annan signal ur minnet och återställer operandordningen med `fxch st1` före additionen. Övriga anrop använder fortfarande minne där ordning eller en gemensam stackoperation inte kunde fastställas.

En mellanversion som delade adresskolumner men saknade den nya prövningen av högeroperander och fasta adresser per instruktion gav 7 798 byte och noll stacklänkar. De ytterligare 29 sparade byten gäller båda ändringarna tillsammans.

## Beacon

| Variant | Instruktioner | Kod | Data | Totalt | Patchdata | BSS | Stacklänkar |
|---|---:|---:|---:|---:|---:|---:|---:|
| Snabbexport | 430 | 1 316 | 1 397 | 2 713 | 119 | 480 | 5 |
| specialized-relative | 435 | 1 305 | 1 381 | **2 686** | 119 | 480 | 5 |
| specialized-split-relative | 440 | 1 324 | 1 368 | 2 692 | 115 | 480 | 5 |

Alla tre varianterna behåller samma storlek och antal stacklänkar som i §55.

## Verifiering

NASM med `-Werror -w-label-orphan -f win32` accepterade samtliga 75 varianter av Fluxerator och 24 av Beacon. Alla hade elva respektive sex nodrutiner utan instansspecifika kodsvansar och en respektive fem stacklänkar.

Kör `cargo test --release --test conditional_signals -- --include-ignored` på Windows med NASM, rust-lld och x86-biblioteken i Windows SDK. Proven omfattar en respektive två signaler till samma definition, dynamiskt val, återkoppling, delade adresser, höger operand vid subtraktion och Float32-avrundning.

Full rendering med `tests/support/render.asm`, `-DTIME_RENDER` och `-DSINGLE_RENDER` gav bitidentisk stereo mot §55 i snabbexporten och båda relativa varianterna för vardera låten. Jämförelsen omfattade alla 47 747 368 PCM-byte för Fluxerator och 23 040 000 för Beacon. De tre jämförda ASM-filerna för Beacon var även byteidentiska med §55. Ingen manuell lyssning gjordes.
