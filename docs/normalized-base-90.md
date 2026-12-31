# Gemensam bas för normaliserade parametrar

I tabellfri export läser ett skript råa parametrar via ESI. Normaliseringsspegeln har en Float32-kopia per byte med värdet i8/128. Den tidigare makroexpansionen använde 14 byte vid varje läsning, även när flera parametrar hämtades från samma post.

När läsningarna är tillräckligt många beräknar rutinen i stället adressen till postens första speglade värde en gång. Exempel med ECX och parameterindex 2 respektive 4.

```asm
    mov ecx, esi
    sub ecx, patches_data
    lea ecx, [normalized+ecx*4]
    fld dword [ecx+8]
    fmul dword [ecx+16]
```

ECX kostar 15 byte i början av rutinen. Om ECX används av koden eller en hjälprutin kan exportern låna EBP för 17 byte inklusive push och pop, förutsatt att rutinen inte behöver EBP. En läsning kostar som mest 3 byte med kort offset eller 6 med bred. Det äldre normaliseringsmakrot behålls när vinsten inte täcker kostnaden eller register och kontrollflöde inte kan verifieras. Direkta aritmetiska minnesoperander väljs därefter.

## Fluxerator-shared vid 44 100 Hz

Före ändringen (45ed2ed) fanns 31 statiska makroläsningar. 30 kan använda en gemensam bas. FLD med en enda läsning behåller makrot. Talen nedan avser byte i skriptrutinerna i det assemblerade objektet. De inkluderar även effekter på räkneinstruktioner och hoppavstånd.

| Rutin | Läsställen | Register | Strict före → efter | Compact före → efter |
|---|---:|---|---:|---:|
| FST | 3 | EBP | 157 → 141 | 157 → 141 |
| DLL | 7 | ECX | 666 → 602 | 632 → 568 |
| VCO | 6 | EBP | 633 → 580 | 538 → 485 |
| ENV | 6 | EBP | 431 → 379 | 396 → 347 |
| VCF | 2 | EBP | 200 → 195 | 188 → 183 |
| OUT | 4 | ECX | 271 → 234 | 251 → 214 |
| PAN | 2 | EBP | 65 → 58 | 65 → 58 |

| Byte | Strict före | Strict efter | Compact före | Compact efter |
|---|---:|---:|---:|---:|
| .text | 3 506 | 3 272 | 3 290 | 3 059 |
| .data | 3 884 | 3 884 | 3 884 | 3 884 |
| .bss | 5 979 960 | 5 979 960 | 5 979 960 | 5 979 960 |
| INSTANT | 4 091 | 4 103 | 4 080 | 4 087 |
| SLOW | 3 798 | 3 823 | 3 791 | 3 807 |

Samma [mätmetod som i fas 88](x87-memory-88.md). Snabb ASM med två fasta länkningar. Tidigare ASM verifierades mot underlaget från fas 89. Win32-renderingen i respektive läge var bitidentisk före och efter över alla 5 968 421 stereosampel.

Mindre maskinkod gav större packade filer i båda försöken. Packaren kan därför även prova den äldre adresseringen med direkta minnesoperander eller separata laddningar. Alternativen måste klara kontrollen av skyddad kod och vinnaren ska ge samma PCM som snabbexporten. Ingen full sökning utfördes för Fluxerator.
