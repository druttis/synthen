# Direkta minnesoperander i x87-kod

Vid generering av skriptade rutiner granskar exportern två intilliggande ASM-noder före dispatchlayouten. När en Float32-laddning följs av en binär operation med ST1 som destination och ST0 som högeroperand kan räkneinstruktionen läsa samma minne direkt.

```asm
    fld dword [edx-40]
    fmulp st1, st0
```

blir

```asm
    fmul dword [edx-40]
```

En föregående avrundning med `fstp dword` ligger kvar. Vid subtraktion och division ligger vänsterledet redan i ST0 före laddningen. Därför används `fsub` och `fdiv`. En etikett eller annan mellanliggande nod stoppar bytet. Fasta rutiner och data lämnas orörda.

## Mätning

Fluxerator-shared vid 44 100 Hz, jämfört med aa65652. Sektionsstorlekar från NASM Win32 utan uppspelningskod. EXE med tools/play.asm, Windows SDK x86 och Crinkler 3.0b. HASHTRIES 1, INSTANT med HASHSIZE 4, SLOW med HASHSIZE 64 och ORDERTRIES 0. Storlekar i byte.

| Mått | Strict före | Strict efter | Compact före | Compact efter |
|---|---:|---:|---:|---:|
| .text | 3 577 | 3 457 | 3 323 | 3 241 |
| .data | 3 977 | 3 977 | 3 977 | 3 977 |
| .bss | 5 980 332 | 5 980 332 | 5 980 332 | 5 980 332 |
| INSTANT | 4 111 | 4 121 | 4 087 | 4 098 |
| SLOW | 3 827 | 3 834 | 3 810 | 3 813 |

Strict ersatte 20 additioner, 8 subtraktioner, 25 multiplikationer och 5 divisioner. Compact ersatte 12, 7, 19 respektive 3. För båda lägena var hela Win32-renderingen med tests/support/render.asm och SINGLE_RENDER bitidentisk mot samma läge före ändringen. Varje jämförelse omfattade 47 747 368 byte, totalt 5 968 421 stereosampel per rendering.

## Val vid packning

Tabellen visar två fasta länkningar av Snabb ASM. Den mindre maskinkoden gav i båda fallen större packade filer. Därför genererar Minsta ASM och Minsta EXE även separata laddningar från samma analys för avvikande CALL/RET-varianter i valt läge. Dessa kandidater heter `vm-loads-…` och måste klara NASM- och COFF-kontrollen mot motsvarande layout. Även en ändrad hoppbredd i skyddad kod kan diskvalificera en variant. Minsta verifierade packade storlek avgör med Snabb ASM som ljudreferens. Ingen full sökning utfördes för Fluxerator.
