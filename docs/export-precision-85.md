# Strict och Compact

Välj precision i F6 eller lägg till `--compact` efter utdatafilen på kommandoraden. Standardläget Strict behåller Float32. Compact använder befintlig Extended-kodgenerering för skriptad DSP. Mellanvärden kan ha högre precision på x87-stacken. Skrivningar till Float32-minne avrundar fortfarande och fasta VM-rutiner är oförändrade.

För varje läge väljer snabbexport och packning samma referenslayout. Packaren jämför hela stereorenderingen bit för bit med den referensen innan den publicerar en vinnare. Strict kan som tidigare pröva Extended-kandidater om de ger exakt samma PCM som Strict. Compact jämför mot sin egen snabbexport. Det finns ingen tolerans för ytterligare ljudskillnader.

## Mätning på Fluxerator-shared

Snabb ASM vid 44 100 Hz, NASM Win32 utan värdkod för sektionsmåtten. EXE med samma tools/play.asm, Windows SDK x86 och Crinkler 3.0b. HASHTRIES 1, INSTANT med HASHSIZE 4 och SLOW med HASHSIZE 64 och ORDERTRIES 0. Alla storlekar i byte.

| Mått | Strict | Compact | Skillnad |
|---|---:|---:|---:|
| .text | 3 577 | 3 344 | −233 |
| .data | 3 977 | 3 977 | 0 |
| .bss | 5 980 332 | 5 980 532 | +200 |
| INSTANT | 4 111 | 4 092 | −19 |
| SLOW | 3 827 | 3 811 | −16 |

Compact behåller fler lokala minnesplatser eftersom optimeringen i §84 förutsätter Float32. Resultaten gäller två fasta packningsinställningar. De säger inget om vilken variant som vinner en full sökning.

Win32-rendering med tests/support/render.asm och SINGLE_RENDER gav 5 968 421 stereosampel per läge. Första skillnaden uppstod vid nollbaserat index 159 159, cirka 3,61 s. Det kvadratiska medelvärdets rot för differensen över båda kanalerna var 0,00002088 och största absoluta skillnaden var 0,01613. Tre stereosampel hade en avvikelse större än 0,01 i någon kanal. Alla värden var ändliga. Inget lyssningstest gjordes.
