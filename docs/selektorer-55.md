# Flervalsvillkor och kompakta selektorer

## Från DSP till maskinkod

Se [DSP-hjälpen](dsp.md) för syntax. Kompilatorn översätter `switch` till samma villkor som befintlig DSP använder. Den beräknar väljaren en gång. Vid export kan den följa lokala heltal tillbaka till rena uttryck av fasta parametrar. Alternativ som ingen instans använder kan då försvinna ur den gemensamma rutinen.

För varje statiskt test samlar exportören sant eller falskt i instansordning. Identiska utfall delar testbit. Upp till åtta bitar ryms i en byte som läses med `test` och villkorligt hopp. Annan aritmetik får fortfarande hela värdet. För fler än åtta ömsesidigt uteslutande utfall kan en byte ange alternativets nummer. Noll betyder normalt ingen träff. Om 256 alternativ täcker alla instanser används även noll som alternativ.

En sluten kedja med tät numrering och enkla grenar kan använda en relativ tabell. Exportören begränsar den till 255 alternativ och högst 240 IR-instruktioner fram till standardgrenen. Vid mellanliggande beräkningar eller osäker hoppstruktur ligger de separata testerna kvar. Dynamiska heltal kan jämföras direkt i CPU:n.

### Kostnad för själva grenvalet

Isolerat NASM-prov med Win32-objekt, en byte vid `[esi]`, korta hopp och identiska grenkroppar med `mov eax, i` och `ret`. Kroppar och standardgren är borträknade. Kedjan använder `cmp byte` och `jne`. Tabellen använder två `movzx`, `add` och indirekt `jmp` samt en 16-bitars post per alternativ inklusive standardgrenen.

| Antal tester | Kedja, byte | Tabellkod | Tabelldata | Tabell totalt |
|---:|---:|---:|---:|---:|
| 3 | 15 | 18 | 8 | 26 |
| 9 | 45 | 18 | 20 | 38 |
| 10 | 50 | 18 | 22 | 40 |

Detta förklarar varför en tabell kan löna sig för många alternativ. I Fluxerators VCO och FOP räcker tre bitprov per rutin.

## Fluxerator

Samma lokala Fluxerator-49.json, [varianter och mätmetod som i §54](stacktransport-54.md). Kör `synthen --export-variants SONG.json DIR --byte-pool --opcode-orders`. Siffrorna avser NASM Win32 utan Crinkler och uppspelningsvärd. NDISASM räknar instruktioner. Konstanter och tabeller i kodsektionen ingår i data. Patchdata är en del av data. BSS ingår inte i totalen.

| Variant | Instruktioner | Kod | Data | Totalt | Patchdata | BSS |
|---|---:|---:|---:|---:|---:|---:|
| Original 4klang | 548 | 1 434 | 3 097 | 4 531 | – | 271 466 084 |
| §54 operands-relative-frequency | 1 401 | 3 986 | 4 282 | 8 268 | 1 926 | 5 982 848 |
| §55 snabbexport | 1 307 | 3 763 | 5 675 | 9 438 | 2 642 | 5 985 768 |
| §55 operands-frequency | 1 300 | 3 843 | 4 076 | 7 919 | 1 694 | 5 981 920 |
| §55 operands-relative-frequency | 1 305 | 3 812 | 4 050 | **7 862** | 1 694 | 5 981 920 |
| §55 operands-split-relative-frequency | 1 310 | 3 831 | 4 055 | 7 886 | 1 699 | 5 981 124 |

Med samma relativa opkodtabell sparar vi 174 byte kod och 232 byte patchdata, totalt 406 byte (4,9 %). Till originalet återstår 2 378 byte kod och 953 byte data. Snabbexporten går från 9 844 till 9 438 byte.

| Rutin | Anrop i patcharna | Kod inkl. RET §54 → §55 | Operandbyte per anrop §54 → §55 | Sparad data |
|---|---:|---:|---:|---:|
| VCO | 24 | 703 → 676 | 12 → 10 | 48 |
| FOP | 31 | 213 → 186 | 9 → 7 | 62 |

Båda rutinerna ersätter tre villkorsbyte med en. FOP har fortfarande sex adressbyte utöver väljaren. Fluxerator har fortfarande noll stacklänkar. Alla 75 varianter har elva nodrutiner utan instansspecifika kodsvansar.

## Beacon

| Variant | Instruktioner | Kod | Data | Totalt | Patchdata | BSS |
|---|---:|---:|---:|---:|---:|---:|
| Snabbexport | 430 | 1 316 | 1 397 | 2 713 | 119 | 480 |
| specialized-relative | 435 | 1 305 | 1 381 | **2 686** | 119 | 480 |
| specialized-split-relative | 440 | 1 324 | 1 368 | 2 692 | 115 | 480 |

Den relativa varianten minskar från 2 723 till 2 686 byte. Fem stacklänkar finns kvar. Samtliga 24 varianter har sex nodrutiner utan instansspecifika kodsvansar.

## Verifiering

NASM accepterade alla 99 varianter med `-Werror -w-label-orphan -f win32`. För vardera låten kördes snabbexporten, den relativa varianten och den delade relativa varianten med `tests/support/render.asm`, `-DTIME_RENDER` och `-DSINGLE_RENDER`. Varje komplett stereoström matchade den relativa Synthen-exporten från §54 byte för byte. Fluxerator gav 47 747 368 byte och Beacon 23 040 000 byte. Originalet från 4klang är storleksreferens. Ingen manuell lyssning gjordes.

De syntetiska proven i `tests/selectors.rs` och `tests/switch_dsp.rs` kan köras med `cargo test --release --test selectors --test switch_dsp -- --include-ignored` på Windows med NASM, rust-lld och x86-biblioteken i Windows SDK. I tabellprovet får varje alternativ i tur och ordning ett extra spår så att fel ordning i tabellen märks i mixen.
