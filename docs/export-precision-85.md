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

I fas 85 behöll Compact fler lokala minnesplatser eftersom optimeringen i §84 då förutsatte Float32. Resultaten gäller två fasta packningsinställningar. De säger inget om vilken variant som vinner en full sökning.

Win32-rendering med tests/support/render.asm och SINGLE_RENDER gav 5 968 421 stereosampel per läge. Första skillnaden uppstod vid nollbaserat index 159 159, cirka 3,61 s. Det kvadratiska medelvärdets rot för differensen över båda kanalerna var 0,00002088 och största absoluta skillnaden var 0,01613. Tre stereosampel hade en avvikelse större än 0,01 i någon kanal. Alla värden var ändliga. Inget lyssningstest gjordes.

## Kortlivade lokaler i fas 86

Compact använder nu samma analys av livslängd och stackdjup som Strict. Vid en säker privat skrivning och omedelbar användning kan resultatet ligga kvar i ett x87-register utan avrundning i Compact. Tillstånd som behövs nästa sample ligger kvar i minnet. Packaren jämför fortfarande varje vinnare bit för bit med snabbexporten i valt läge.

Samma låt och mätmetod som ovan. Strict gav byteidentisk ASM. I Compact försvann fyra statiska fld/fstp dword via edx i den delade DLL-rutinen, från 23 till 19. Ingen annan skriptrutin fick färre sådana instruktioner.

| Byte i Compact | Före (b89146d) | Efter | Skillnad |
|---|---:|---:|---:|
| .text | 3 344 | 3 334 | −10 |
| .data | 3 977 | 3 977 | 0 |
| .bss | 5 980 532 | 5 980 332 | −200 |
| INSTANT | 4 092 | 4 091 | −1 |
| SLOW | 3 811 | 3 809 | −2 |

Jämfört med föregående Compact skilde sig 4 768 207 av 5 968 421 stereosampel i minst en bit. Första skillnaden låg vid index 170 884 (3,875 s). RMS för differensen var 0,00001704 och största absoluta skillnaden 0,02096. Två stereosampel avvek med mer än 0,01. Alla värden var ändliga. Jämfört med Strict var signal/brusförhållandet med differensen som brus 90,11 dB. Ingen lyssningsbedömning gjordes.

## Direkt återläsning i fas 87

När varje anrop av en skriptad rutin skriver ett Float32-värde och omedelbart läser samma plats kan Compact använda `fst dword`. Minnet får fortfarande en avrundad kopia. Den direkta konsumenten använder värdet i ST0. Efterföljande läsningar och nästa sample ser den lagrade kopian. Ett hoppmål vid läsningen, en fas- eller heltalsskrivning eller blandade anrop där vissa bara skickar signalen vidare hindrar bytet.

Samma låt och mätmetod som ovan. Strict gav byteidentisk ASM. Compact tog bort fem laddningar i delade rutiner, en i VCO, tre i ENV och en i VCF. De två skrivningarna med direkt återläsning via [ebx] i DLL omfattas inte av regeln.

| Byte i Compact | Före (1f722b8) | Efter | Skillnad |
|---|---:|---:|---:|
| .text | 3 334 | 3 323 | −11 |
| .data | 3 977 | 3 977 | 0 |
| .bss | 5 980 332 | 5 980 332 | 0 |
| INSTANT | 4 091 | 4 087 | −4 |
| SLOW | 3 809 | 3 810 | +1 |

Av 5 968 421 stereosampel skilde sig 4 335 356 i minst en bit mot föregående Compact. Första skillnaden låg vid index 159 158. Alla värden var ändliga. RMS för differensen var 4,70 × 10⁻⁸ och största absoluta skillnaden 1,13 × 10⁻⁶. Ingen lyssningsbedömning gjordes.
