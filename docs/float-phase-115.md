# Floatfas i DSP

Fas i varv beräknas nu med `fract`. Se [DSP-hjälpen](dsp.md#floatfas).
Äldre egna skript med heltalsfas behöver ändras manuellt, även om de är
sparade kopior av fabriksnoder. Projektfiler skrivs inte om automatiskt.

| Tidigare uttryck | Ersättning med float p i varv |
|---|---|
| `phaseadd(p, d)` | `fract(p + d)` |
| `phasefloat(p)` | `p` |
| `phasesin(p)` | `sin(TAU * p)` |
| `phasesaw(p)` | `2 * p - 1` |
| `phasesquare(p)` | `if p < 0.5 { y = 1; } else { y = -1; }` |
| `phasetri(p)` | `1 - abs(4 * p - 2)` |
| `afract(x)` | `fract(x)` |

Ändra också typen för fasminnet och skala om eventuella startvärden.
Precisionen ändras. Delay samlar små steg i en separat float i enheter
om 1/1024 varv. Vid en halv period och Rate 0,0625 skulle direkt addition
av 2⁻²⁶ varv till en f32 annars låsa svepet. Impulsprovet med avtagande
hastighet verifierar att läshuvudet fortsätter röra sig.

Fluxerator-shared använder redan vanlig floatfas. Snabbexporten skiljer
sig enbart genom att det inaktiva villkorsblocket för afract försvunnit.
Efter att samma block tagits bort i §114:s vinnande ASM och spelaren
byggts om enligt [mätmetoden](export-114.md) är den packade filen
byteidentisk, 3496 byte. Ingen ny kandidatsökning ingick i den kontrollen.
