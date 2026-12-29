# Stackbaserad signaltransport i x87-exporten

## Från graf till anrop

Den nya Float32-varianten `stack-ir` planerar signalerna före fysisk minneslayout. Varje anrop har ordnade in- och utgångar, minnesläsningar, skrivningar och en övre gräns för stackdjupet. Samma noddefinition får en gemensam rutin i hela låten. Statiskt valda grenar kan använda olika delar av kontraktet enligt §56. Editorn, DSP-språket och snabbexporten är oförändrade.

1. Kompilatorn sammanför de säkra läsningarna och skrivningarna för varje definition. En port som aldrig kan föra en signal mellan två anrop via stacken får behålla sin minnesåtkomst i rutinen. Om en enda instans kan utnyttja porten får övriga anrop anpassa sig till samma kontrakt.
2. Planeraren följer signalernas livslängd inom varje del av patchen. Den kan kopiera ett värde på toppen eller längre ned, byta plats på operander, ladda, lagra och släppa värden. Den bevarar minne för bland annat återkoppling, ACTIVE och Global.
3. En separat simulering kontrollerar identiteter och ordning, även när två operander har samma värde. Den räknar in rutinens temporärer i gränsen på åtta x87-platser och kräver tom stack vid varje delslut. En nod får inte lämna en utgång ovanpå en ännu oläst stackingång. Osäkra kontrakt får använda minne. Om hela planen underkänns används den tidigare exportvägen.

I ASM visar `; stack-ir: active` att planen används. Vid reservväg anges orsaken efter `; stack-ir: fallback`. En stacklänk räknas en gång per signal inom en planerad del, även vid flera läsare. Routing räknas separat som statiska anrop i patchströmmen.

## Mätning utan Crinkler

Samma lokala underlag och [mätmetod som i fas 57](instrumentlankar-57.md). Kör `synthen --export-variants SONG.json DIR --byte-pool --opcode-orders` för Fluxerator och utelämna `--byte-pool` för Beacon. Tabellen avser Win32-objekt utan uppspelningsvärd. Data inkluderar patchdata, konstanter och tabeller i kodsektionen. BSS ligger utanför totalen.

### Fluxerator

| Variant | Instruktioner | Kod | Data | Totalt | Patchdata | BSS | Länkar |
|---|---:|---:|---:|---:|---:|---:|---:|
| Original 4klang | 548 | 1 434 | 3 097 | 4 531 | – | 271 466 084 | – |
| §57 operands-relative-frequency | 1 301 | 3 795 | 3 953 | 7 748 | 1 597 | 5 981 532 | 18 |
| stack-ir | 1 281 | 3 779 | 4 038 | 7 817 | 1 644 | 5 981 556 | 35 |
| stack-ir-relative-frequency | 1 286 | 3 736 | 4 006 | **7 742** | 1 644 | 5 981 556 | 35 |
| stack-ir-split-relative-frequency | 1 291 | 3 755 | 4 023 | 7 778 | 1 661 | 5 980 532 | 35 |

Instrumenten går från 17 till 33 länkar och FX från en till två. Till de elva nodrutinerna kommer tre generella routingrutiner med 45 STORE, 17 LOAD och 10 EXCHANGE i den relativa varianten. Maskinkoden minskar med 59 byte. Patchdata ökar med 47 byte och övriga data med 6. Nettovinsten blir 6 byte. Av de 3 211 byte som återstår till originalet ligger 2 302 i koden och 909 i data.

### Beacon

| Variant | Instruktioner | Kod | Data | Totalt | Patchdata | BSS | Länkar |
|---|---:|---:|---:|---:|---:|---:|---:|
| §57 specialized-relative | 435 | 1 305 | 1 381 | 2 686 | 119 | 480 | 5 |
| stack-ir | 427 | 1 308 | 1 397 | 2 705 | 119 | 448 | 9 |
| stack-ir-relative-frequency | 432 | 1 297 | 1 381 | **2 678** | 119 | 448 | 9 |
| stack-ir-split-relative-frequency | 437 | 1 316 | 1 368 | 2 684 | 115 | 448 | 9 |

Beacon behåller sex nodrutiner. De fyra extra länkarna kräver inga separata routinganrop i den relativa varianten. Den sparar 8 byte kod och 32 byte BSS.

## Verifiering

NASM med `-Werror -w-label-orphan -f win32` accepterade alla 90 varianter av Fluxerator och 39 av Beacon. Alla 30 nya varianter använde stackplanen utan instansspecifika kodsvansar. De 99 tidigare ASM-filerna var byteidentiska med §57.

Kör `cargo test --release --test stack_ir -- --include-ignored` på Windows med NASM, rust-lld och x86-biblioteken i Windows SDK. Enhetstesterna i `signal/schedule.rs` ingår i den ordinarie testsviten.

Full rendering med `tests/support/render.asm`, `-DTIME_RENDER` och `-DSINGLE_RENDER` gav bitidentisk stereo mot §57 för alla tre tabellerade stackvarianterna per låt. Jämförelsen omfattade 47 747 368 PCM-byte för Fluxerator och 23 040 000 för Beacon per variant. Renderingar kördes parallellt och tiderna används därför inte för prestandajämförelser. Ingen manuell lyssning gjordes.
