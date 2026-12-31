# Exponentiella parameterkolumner

På Fluxerator-shared vid 44 100 Hz återstod en varierande Float32-kolumn i de skriptade rutinerna efter [fas 89](parameter-columns-89.md). Konstantvikningen hade ersatt releaseparametern med ett förberäknat värde. Nu kodar exportern de 20 koefficienterna med 20 byte i stället för 80. ENV:s parameterpost minskar från 12 till 9 byte.

## Urval och kostnad

Efter de enklare kodningarna söker exportern efter varje Float32-bitmönster i en fallande tabell med de 128 resultaten av exp2(−24 × k/128). Tabellen finns bara i Rust. Spelaren läser k/128 ur normaliseringsspegeln, multiplicerar med −24 och använder befintlig vm_exp2. Compact avrundar också resultatet till Float32. Avkodning görs vid läsning och kostar därför extra beräkning under release. Renderingstiden har inte jämförts.

Valet gäller countdown och är oberoende av nodnamn. Minst åtta instanser ger en bruttobesparing på minst 24 byte för en tidigare separat kolumn. Gränsen är en tumregel. Flera läsställen kan göra avkodningen dyrare. En enda avvikelse i sista biten utesluter kodningen. Detsamma gäller otillräckligt stackutrymme vid någon läsning eller delning med en heltalsoperand som behöver samma bitmönster.

## Mätning

Bas 20c8199. [Samma mätmetod som i fas 88](x87-memory-88.md) med snabb ASM och två fasta Crinkler-inställningar. Ingen full sökning.

| Byte | Strict före | Strict efter | Compact före | Compact efter |
|---|---:|---:|---:|---:|
| .text | 3 272 | 3 282 | 3 059 | 3 071 |
| .data | 3 884 | 3 824 | 3 884 | 3 824 |
| .bss | 5 979 960 | 5 979 720 | 5 979 960 | 5 979 720 |
| INSTANT | 4 103 | 4 069 | 4 087 | 4 059 |
| SLOW | 3 823 | 3 786 | 3 807 | 3 772 |

Hela Win32-renderingen gav bitidentisk PCM mot respektive referens över 5 968 421 stereosampel. Ett separat Win32-prov körde alla 128 k genom x87 med samma multiplikator och genererad vm_exp2, med Float32-lagring efter anropet. Alla bitmönster stämde i båda lägena på testmaskinen.
