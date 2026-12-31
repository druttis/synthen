# Implicit slotadress i patchströmmen

Bas 1e2cd01. Fluxerator-shared vid 44,1 kHz använder 286 opkodsbyte och 1205 operandbyte i den tidigare vinnande patchströmmen. VMOP_FSTO förekommer 45 gånger och VMOP_FLD 17 gånger. Båda använder en byte för slotadressen.

## Kodning

Packaren provar en instruktion i taget. Övriga ID:n behåller sin inbördes frekvensordning. Den valda instruktionen får sista ID:t som bas. Vid exempelvis bas 15 och slot 36 blir hela kommandot en byte med värdet 51.

```nasm
    db VMOP_FSTO+36
```

Efter femton DEC EAX är EAX lika med 36. END börjar på noll och ger ett negativt resultat. Därmed räcker teckenflaggan för att skilja fallen åt.

```nasm
    dec eax
    js VMOP_END_node
VMOP_FSTO_node:
    fstp dword [edi+eax*4]
    ret
VMOP_END_node:
    pop ecx
    ret
```

Det här formatet kan använda byte 255 eftersom bred avkodning är avstängd. Om någon slot inte ryms, om en operand inte är exakt en byte eller om rutinen delar svans med en annan instruktion uteblir kandidaten. Kodning, storlek och prefix beräknas före skydd av layouten. Snabbexporten och övriga packalternativ är oförändrade.

## Mätning

NASM 3.02 win32, tools/play.asm, Crinkler 3.0b FAST 64 1000 med HASHTRIES 1. Packning med --pack-exe --optimize-calls --outline --size-budget 24. Den extra sökningen använder sammanhållen ström med gemensam prolog, inline-dispatch, RET och separata datasektioner. Den prövar samma väljarkod och literalpool som jämförelsevarianterna från §102. Fler DEC per FSTO kan kosta renderingstid. Optimeringsmålet är minsta fungerande EXE.

| Format | Patchbyte | Minsta EXE i byte |
|---|---:|---:|
| Tidigare sökning | 1491 | 3545 |
| Implicit FLD | 1474 | 3542 |
| Implicit FSTO | 1446 | 3537 |

En förstudie med båda adresserna implicita i samma ström gav 3550 byte med den tidigare vinnarens övriga inställningar. Den kombinationen ingår inte i packarens sökning.

Vinnaren vm-math-absolute-legacy-slot-fsto-11-dec-inline-ret+data-FAST-64-1000 använder inline fract och exp2. Av 172 byggen misslyckades inget. Referensen och den minsta kandidaten klarade helrendering enligt §94. Jämfört med förra vinnaren ökade maskinkoden från 2640 till 2675 byte och initierade data minskade från 3795 till 3750 byte. Sektionsstorlekarna gäller låtobjektet utan värd och BSS. Den packade filen ligger 1074 byte över den tidigare uppmätta 4klang-referensen på 2463 byte.
