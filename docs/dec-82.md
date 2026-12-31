# Tabellfri VM med DEC-dispatch

Kör `synthen --export-vm song.json vm.asm` för en spelare med `CALL` per instruktion och `RET` i nodrutinerna. Vanliga rutiner ligger direkt i kedjan. Kommandon och operander har separata strömmar när layouten ryms. I annat fall används en sammanflätad ström. Snabb ASM, `--export-asm` och `--export-demo` använder samma tabellfria spelare.

## Läs den genererade koden

`CODE_` anger en dynamisk DSP-rutin och `VMOP_` en inbyggd instruktion. Båda använder samma ID-rymd. ID 1 går till den mest frekventa instruktionen, ID 2 till nästa. Vid lika antal används ursprungsordningen. Antalet räknas över de lagrade kommandona efter att identiska strömmar slagits ihop. Det är en uppskattning av hur ofta spelaren kommer att exekvera varje instruktion.

I den sammanflätade varianten kan början se ut så här.

```nasm
vm_next:
    movzx eax, byte [esi]
    inc esi
    call vm_dispatch
    jmp vm_next
vm_dispatch:
    dec eax
    jnz VMOP_FSTO_skip
VMOP_FSTO_node:
    movzx eax, byte [esi]
    inc esi
    fstp dword [edi+eax*4]
    ret
VMOP_FSTO_skip:
    dec eax
    ; fortsättning
```

ID 0 är alltid `VMOP_END`. Första DEC ger −1 och inget steg väljer en nod. Sist i kedjan tar `pop ecx` bort returadressen till loopen. `ret` avslutar då hela patchsegmentet. Vid separata strömmar läser loopen kommandopositionen före CALL. Segmentets anropare ansvarar fortfarande för att ta bort positionen från stacken.

ID 1–254 tar en byte. Vid minst 255 rutiner kan markören 255 följas av ett 32-bitars ID. Då måste opkodernas ordning vara känd när Global- och Voice-adresser beräknas. Om bytebredden skulle ändras bygger exportern om strömmen med den nya ordningen från samma graf. Små spelare saknar kontrollen av markören.

## Jämför layouter

Kör `synthen --export-variants song.json varianter`. Namn som börjar med `vm-dec-` saknar hopptabell. `split-` anger separata strömmar. Suffixet `-ret` anger CALL per instruktion. Övriga DEC-varianter hoppar tillbaka till läsloopen från varje rutin.

- **inline** placerar rutinens kod direkt efter JNZ. NASM väljer kort eller långt hopp.
- **dense** använder JZ till en separat rutin för varje ID.
- **mixed** placerar små VM-instruktioner direkt i kedjan och håller DSP och ACTIVE utanför.

Par med delad CF-ingång ligger alltid tillsammans utanför kedjan. Det gör att STORE kan läsa ADD:s STC som en omedelbar operand även om de två instruktionerna har olika frekvens.

Minsta ASM, Minsta EXE och `tools/pack-song.ps1` använder samma Rust-packare. Bara tabellfria DEC-kandidater med CALL/RET kan vinna. Äldre hopptabeller finns kvar för diagnostik i `--export-variants`. Packaren får bara publicera en ljudverifierad kandidat.

## Mätning

Lokal `Fluxerator/Fluxerator.json`, samma spelare, verktyg och fasta INSTANT-inställningar som i [föregående mätning](vm-81.md). Storlekar i byte från Crinkler 3.0b inklusive uppspelningskod. Kod och data gäller CALL/RET före packning. De sista kolumnerna visar hela EXE-filen.

| Layout | Kod | Data | EXE med RET | EXE med JMP |
|---|---:|---:|---:|---:|
| Relativ tabell | 9 760 | 4 336 | 5 426 | – |
| DEC inline | 9 858 | 4 334 | 5 415 | 5 516 |
| DEC dense | 9 930 | 4 334 | 5 443 | 5 552 |
| DEC mixed | 9 906 | 4 334 | 5 439 | 5 552 |
| Separat ström, relativ tabell | 9 778 | 4 362 | 5 456 | – |
| Separat ström, DEC inline | 9 876 | 4 364 | 5 450 | 5 554 |
| Separat ström, DEC dense | 9 948 | 4 364 | 5 494 | 5 580 |
| Separat ström, DEC mixed | 9 924 | 4 364 | 5 478 | 5 590 |

Den minsta DEC-varianten med RET sparade 101 byte jämfört med JMP i samma layout och 11 byte jämfört med relativ tabell. Resultatet gäller denna låt och dessa inställningar.

Med `tests/support/render.asm`, SINGLE_RENDER och TIME_RENDER gav både den tidigare relativa tabellen och DEC inline med RET samma 5 968 421 stereosample i båda strömlayouterna. SHA-256 över PCM var `4331d15ad3369e12960ac2e45977bb9face3f1cedb6cf0366c54a4f773cc0cd1`. Samtliga sex DEC-varianter med JMP gav samma resultat.

Vid en samtidig körning tog relativ tabell 169,88 s och DEC inline med RET 176,06 s med sammanflätad ström. Med separata strömmar tog DEC inline med RET 176,70 s. Tiderna är enstaka observationer under parallell belastning. En extra omlänkning av referensen med separata strömmar blockerades av att samma testspelare redan kördes. Den körningen slutfördes med rätt PCM men används inte för tidsjämförelsen.

## Tester

```powershell
cargo test --release --test stack_ir -- --include-ignored
cargo test --release --lib -- --include-ignored countdown
```
