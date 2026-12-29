# Kompakt x87-kod för stack-IR

I Fluxerator minskar koden med **271 byte** jämfört med den ordinarie stack-IR-exporten i [§58](stack-ir-58.md). Patchström, data och minneslayout är oförändrade för samma dispatch. Jämfört med det separata [mätprovet i §59](routing-59.md) minskar summan av kod och data med 241 byte. Det provets val av minnesportar ingår inte i den nya varianten.

## Så används varianten

Kör `synthen --export-variants SONG.json DIR --byte-pool --opcode-orders` för Fluxerator och utelämna `--byte-pool` för Beacon. Jämför filer med samma suffix efter `stack-ir` och `stack-compact`. Grundvarianten använder JMP. Suffixet `-relative-frequency` anger relativ CALL-tabell med frekvensordnade opkoder och `-split-relative-frequency` har dessutom separata strömmar.

Kandidaten förutsätter aktiv Float32-stackplan. Reservvägen i §58 och Extended får inga nya varianter. Kompilatorn arbetar på de genererade nodrutinerna före val av dispatch. Därmed behålls samma definitioner och operandordning. Snabbexport och packning är oförändrade.

## Vad varje steg gav

Samma relativa CALL-layout och frekvensordning i varje rad. Stegen är kumulativa. I provbygget aktiverades först parameterbasen, sedan heltalsdelen utan jämförelser, därefter även jämförelser och sist avrundningspasset. Den sista ASM-filen jämfördes byte för byte med CLI-exporten.

| Fluxerator | Instruktioner | Kod | Data | Totalt | Sparat i steget |
|---|---:|---:|---:|---:|---:|
| §58 | 1 286 | 3 736 | 4 006 | 7 742 | – |
| Parameterbas | 1 262 | 3 541 | 4 006 | 7 547 | 195 |
| Heltal och index | 1 247 | 3 503 | 4 006 | 7 509 | 38 |
| Jämförelser | 1 238 | 3 481 | 4 006 | 7 487 | 22 |
| Direkt Float32-lagring | 1 230 | 3 465 | 4 006 | **7 471** | 16 |

I Beacon gav jämförelserna fyra byte mindre kod och övriga steg oförändrad storlek. Den relativa varianten gick från 2 678 till 2 674 byte med 432 instruktioner.

### Parameterbas

Sex rutiner återanvänder en gemensam adress för 27 av Fluxerators 28 normaliserade läsningar. Den sista läsningen i FLD behåller sin tidigare kod. Vid inträdet sparas arraypekaren EBP på CPU-stacken. EBP får adressen till den normaliserade spegeln för det aktuella anropet. Varje läsning kan sedan använda ett fast avstånd från EBP. Arrayindex använder den sparade pekaren via ESP. EBP återställs innan rutinen stegar till nästa arrayområde.

Passet räknar in kostnaden för att spara och återställa EBP, beräkna adressen och läsa den gamla pekaren via ESP. Ett extra adresseringsbyte kan även förlänga lokala hopp. Därför reserveras plats för längre hopp när kort räckvidd inte kan bevisas. Vid okända anrop, osäker stackanvändning, flera ingångar eller otillräcklig besparing behålls ursprungskoden.

### Heltal och grenar

För hela sekvenser med två säkra 32-bitars heltalsläsningar, aritmetik, omslag och lagring används MOV följt av ADD, SUB eller IMUL och lagring av de låga 32 bitarna. Direkt laddning till EAX ersätter även en omväg via x87 för vissa arrayindex. De efterföljande gränskontrollerna ligger kvar. Division och osäkra adressuttryck får behålla sin kod.

Vid jämförelser av heltal lägger CMP vänster operand först. Därför byts x87-hoppet till ett signerat hopp med motsvarande riktning. Ett jämförelsevärde kan också vara exakt noll eller en signerad byte. Flyttalsjämförelser som kan vara oordnade behåller sina paritetstester.

### Avrundning

När en lagring och omladdning via Float32-temporären omedelbart följs av en ny Float32-lagring kan den sista lagringen utföra avrundningen. Denna regel träffar fyra av de 64 paren i Fluxerators §58-export. Den går aldrig över ett hoppmål eller en mellanliggande instruktion.

## Var koden minskade

| Rutin | §58 kodbyte | §61 kodbyte | Sparat |
|---|---:|---:|---:|
| DLL | 854 | 749 | 105 |
| ENV | 449 | 386 | 63 |
| VCO | 677 | 623 | 54 |
| OUT | 279 | 244 | 35 |
| VCF | 220 | 215 | 5 |
| PAN | 65 | 60 | 5 |
| FSTG | 28 | 24 | 4 |

FST, FOP, FLD och ACC behåller sina storlekar. DLL är fortfarande störst och ligger 550 byte över originalets 199 byte. Den relativa exporten har 2 031 byte mer kod och 909 byte mer data än originalets 4 531 byte enligt [§60](instruktioner-60.md).

## Verifiering

Mätning med NASM och NDISASM enligt §60, utan uppspelningsvärd och Crinkler. Data inkluderar tabeller och konstanter i kodsektionen. BSS ingår inte i totalen.

| Låt och layout | Instruktioner | Kod | Data | Totalt | BSS |
|---|---:|---:|---:|---:|---:|
| Fluxerator JMP | 1 225 | 3 508 | 4 038 | 7 546 | 5 981 556 |
| Fluxerator relativ | 1 230 | 3 465 | 4 006 | 7 471 | 5 981 556 |
| Fluxerator delad relativ | 1 235 | 3 484 | 4 023 | 7 507 | 5 980 532 |
| Beacon JMP | 427 | 1 304 | 1 397 | 2 701 | 448 |
| Beacon relativ | 432 | 1 293 | 1 381 | 2 674 | 448 |
| Beacon delad relativ | 437 | 1 312 | 1 368 | 2 680 | 448 |

Kör `cargo test --release --test compact_stack -- --include-ignored` på Windows med NASM, rust-lld och x86-biblioteken i Windows SDK. Enhetstesterna i `src/export/compact_stack` och `src/export/compact_stack.rs` ingår i ordinarie testsvit.

NASM med `-Werror -w-label-orphan -f win32` accepterade 105 varianter av Fluxerator och 54 av Beacon. Alla 129 tidigare filer var byteidentiska med §58. De 30 nya varianterna behöll 35 respektive 9 stacklänkar och saknade instansspecifika kodsvansar.

Full Win32-rendering med `tests/support/render.asm`, `-DTIME_RENDER` och `-DSINGLE_RENDER` gav bitidentisk stereo mot §58 för alla sex rader i tabellen. Varje jämförelse omfattade 47 747 368 PCM-byte för Fluxerator eller 23 040 000 för Beacon. Ingen manuell lyssning gjordes.
