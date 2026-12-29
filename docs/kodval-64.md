# Generella kodval i stack-compact

Fluxerator minskar med **367 byte** före packning. Exportern använder samma regler för alla Float32-definitioner i stack-compact och behåller en rutin per definition. Låtdata, DSP-språk och avrundningslägen är oförändrade.

| Spelare | Instruktioner | Kod | Data | Totalt |
|---|---:|---:|---:|---:|
| Original 4klang | – | 1 434 | 3 097 | 4 531 |
| Fluxerator §62 | 1 142 | 3 231 | 4 006 | 7 237 |
| Fluxerator handprov §63 | 962 | 2 860 | 4 006 | 6 866 |
| Fluxerator §64 | 965 | 2 864 | 4 006 | 6 870 |
| Beacon före | 432 | 1 293 | 1 381 | 2 674 |
| Beacon efter | 422 | 1 273 | 1 381 | 2 654 |

Till originalet återstår 1 430 byte kod och 909 byte data. Jämförelsen gäller storlek. Skillnader i funktion beskrivs i [genomgången](dsp-genomgang-63.md).

## Isolerade ändringar på Fluxerator

| En regel i taget | Instruktioner | Kod | Sparat mot §62 |
|---|---:|---:|---:|
| Direkta minnesoperander | 1 075 | 3 097 | 134 |
| Delat index och bevisade arraygränser | 1 107 | 3 151 | 80 |
| Min/max med FCMOV | 1 108 | 3 163 | 68 |
| Booleska uttryck | 1 121 | 3 185 | 46 |
| Heltalsuppdatering i EAX | 1 132 | 3 213 | 18 |
| Nolltester | 1 136 | 3 219 | 12 |
| FST vid återläsning | 1 138 | 3 222 | 9 |

De booleska uttrycken bevarar läsordningen, vilket totalt kostar två byte jämfört med handprovet. Heltalsuppdateringen behåller PUSH och POP för att återställa EAX och kostar två byte till.

Reglerna gäller igenkända instruktionsföljder. Min/max hanterar även okänd vänsteroperand och väljer vänster vid likhet. FST kräver att värdet redan ryms exakt i Float32. Indexanalysen kräver en nollstartad räknare, positiv konstant gräns och verifierade kontrollvägar. Indirekta hopp och hopptabeller avvisas. I Fluxerator försvinner fem kontroller på korta arrayer. Kontrollerna för fördröjningsbufferten och tabellen finns kvar.

## Reproduktion

Bygg med `cargo build --release --bin synthen`. Använd samma lokala §62-import och Beacon med `synthen --export-variants LÅT KATALOG --byte-pool --opcode-orders`. Jämför `stack-compact-relative-frequency.asm` mot 6872a46. Mät med NASM och NDISASM enligt §60 utan värd, BSS eller Crinkler. För isolering, behåll enbart respektive nytt anrop efter `fold_rounds` i `compact_stack_ir`. De separata mätningarna här gjordes genom att köra respektive Rust-regel på §62:s nodkroppar med återställd `jmp vm_next` före relativ dispatch. Samtliga regler tillsammans gav samma ASM som den nya exporten efter normalisering av radslut.

Kör `cargo test --release --lib` och `cargo test --release --test compact_stack -- --include-ignored` med Win32-verktygen enligt §62. För kombinationen matchade SHA-256 över hela stereoströmmen från `tests/support/render.asm` med TIME_RENDER och SINGLE_RENDER efter borttagning av de 24 tidtagningsbyten. Fluxerator gav 47 747 368 PCM-byte och Beacon 23 040 000. Separata regler storleksmättes. Ingen manuell lyssning eller tidsjämförelse.
