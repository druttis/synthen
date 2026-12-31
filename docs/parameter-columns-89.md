# Signerade parameterkolumner med steg 1/64

Exportern väljer kodning för hela kolumnen eftersom alla anrop av en skriptdefinition delar samma avkodare. En signerad byte dividerad med 128 täcker −1 till 127/128. Den kan därför inte representera +1. Alternativen för positiva värden räcker inte när samma kolumn också innehåller negativa värden.

Den nya avkodningen lagrar k som en signerad byte. Normaliseringen ger k/128 och `fadd st0, st0` ger k/64 utan extra stackplats. Exportern kontrollerar att alla avkodade Float32-bitmönster stämmer, även tecknet på noll. Övriga kortformer och fullbreddslagring finns kvar. Samma byteföljd kan återanvändas för både direkt och dubblerad läsning.

## Fluxerator-shared vid 44 100 Hz

Före ändringen (af3ddef) upptog FST:s multiplikator fyra byte. En av de 31 posterna var +1 och två var −1. Alla 24 unika värden kunde återges exakt som k/64. Patch 4 och 8 delar opkodström vid offset 87 men har var sin parameterström. Därför motsvarar 30 lagrade FST-opkoder 31 uppsättningar operander.

FST gick från 8 till 5 byte per post. Patchoperanderna exklusive 30 byte patchhuvuden gick från 1 358 till 1 265 byte. Alla tre läsställen i rutinen använder samma kolumn. Avkodningen kostar sammanlagt 49 byte mer kod. Normaliseringsspegeln i BSS minskar med 93 × 4 byte. Ingen ny tabell behövs.

| Byte | Strict före | Strict efter | Compact före | Compact efter |
|---|---:|---:|---:|---:|
| .text | 3 457 | 3 506 | 3 241 | 3 290 |
| .data | 3 977 | 3 884 | 3 977 | 3 884 |
| .bss | 5 980 332 | 5 979 960 | 5 980 332 | 5 979 960 |
| INSTANT | 4 121 | 4 091 | 4 098 | 4 080 |
| SLOW | 3 834 | 3 798 | 3 813 | 3 791 |

Samma [mätmetod som i fas 88](x87-memory-88.md). Sektionsstorlekar för Snabb ASM utan uppspelningskod. Crinkler 3.0b med samma tools/play.asm och två fasta inställningar. Ingen full sökning. Båda Win32-renderingarna var bitidentiska med respektive tidigare läge över alla 5 968 421 stereosampel. ASM före ändringen kontrollerades mot den tidigare renderade versionen.

## Återstående Float32-kolumn

I de skriptade rutinerna återstår ENV:s releasekoefficient vid offset 3. DSP-uttrycket är `exp2(-24 * (float(p_release) * 0.0078125))`. Konstantvikningen ersätter beräkningen med dess resultat. Bara 6 av 20 resultat är multiplar av 1/64. De 10 unika resultaten kan alla återskapas som Float32 från en byte med ursprungsformeln i en separat beräkningskontroll. Detta bevisar inte att x87 ger samma avrundning för alla värden. En alternativ kodning behöver även väga in avkodningens kostnad och verifiera PCM. ENV är oförändrad.
