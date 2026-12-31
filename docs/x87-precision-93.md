# x87-precision och kontrollord

**Rättelse i fas 94.** Provet tog bort tre explicita avrundningar och ändrade fract. Compact hade fortfarande Float32-avrundningar i vm_round och i vissa fasta VM-instruktioner. PC64 och Fri var därmed inte fullständiga prov utan mellanavrundning. Mätvärdena gäller de beskrivna provfilerna.

Studie på Fluxerator-shared från 85d14b3 vid 44 100 Hz. Inga ändrade standardlägen. Alla försök utgår från samma snabbexport och samma parametrar. [Packmetod från fas 88](x87-memory-88.md), två fasta länkningar per variant. .data 3 824 byte och .bss 5 979 720 byte genomgående. Ingen full sökning.

## Varianter

Strict och Compact är oförändrade referenser. Båda matchade tidigare helrenderingar bitvis. För övriga prov användes lokala ASM-kopior. PC24, PC53 och PC64 utgår från Compact och tar bort tre mellanavrundningar i DLL och ENV. Efter multiplikation med literal_13 försvinner fstp/fld via [ebx]. Efter literal_14 ersätts fstp/fmul med fmulp och efter releaseberäkningen ersätts fstp/fsub med fsubp. Även fract behåller argumentet på stacken med fld st0 och fsubp i stället för en Float32-kopia i minnet.

PC24 och PC53 laddar 0x007f respektive 0x027f efter fnsave och återställer samma precision efter nedåtavrundning i fract. PC64 använder standardläget 0x037f efter fnsave. Det är signifikandens precision för berörda instruktioner. PC24 har fortfarande större exponentområde än Float32.

Fri använder PC64 utan något fldcw i spelaren. Hybrid använder samma fract som Fri men behåller de tre avrundningarna i DLL och ENV från Compact. Antalet fldcw kontrollerades efter NASM-förbehandling. fnsave och frstor är kvar för att skydda anroparens tillstånd.

```nasm
vm_fract:
    fld st0
    frndint
    fsubp st1, st0
    ftst
    fnstsw ax
    sahf
    jnb .done
    fadd dword [vm_one]
.done:
    ret
```

Bråkdelen beräknas som x minus närmaste heltal. Om resten är negativ adderas ett. Försöket kräver ett ledigt x87-register och använder AX och flaggor. Det finns redan en etta i vm_exp2. Låten använder varken den separata floor-rutinen eller trunkering till heltal. Provet täcker därför inte dessa, full stack eller alla specialvärden. Ett generellt optimeringspass måste kontrollera detta.

## Mätning

Editorns offlineprov editor_buffer_deadlines med 15 aktiva JIT-program kördes med 256 stereosampel per buffert. PCM fångades tillfälligt efter render_with_transport och kapades till samma 5 968 421 stereosampel som Win32-renderingen. Ingen tidsjustering. Första icke-nollvärdet i vänster kanal låg vid sampel 159 158. Felet anges som 20 log10 av RMS för differensen mot JIT över båda kanalerna. Nivåskillnad är 95:e percentilen av absolut skillnad i RMS-nivå per helt block om 4 096 stereosampel med JIT-nivå över −80 dBFS. Spektral avvikelse är RMS av skillnaden i FFT-magnituder delat med RMS av JIT-magnituderna över båda kanalerna, Hann-fönster och samma blockstorlek utan överlapp. Måtten är inga hörseltester.

| Variant | FLDCW i kod | .text | INSTANT | SLOW | Fel dBFS | Nivåskillnad dB | Spektral avvikelse |
|---|---:|---:|---:|---:|---:|---:|---:|
| Strict | 2 | 3 282 | 4 069 | 3 786 | −143,22 | <0,001 | <0,001 % |
| Compact | 2 | 3 071 | 4 059 | 3 772 | −96,34 | <0,001 | 0,002 % |
| PC24 | 3 | 3 068 | 4 054 | 3 765 | −29,45 | 0,086 | 5,466 % |
| PC53 | 3 | 3 068 | 4 054 | 3 765 | −68,54 | <0,001 | 0,053 % |
| PC64 | 2 | 3 062 | 4 048 | 3 765 | −68,54 | <0,001 | 0,053 % |
| Fri | 0 | 3 057 | 4 033 | 3 757 | −68,54 | <0,001 | 0,053 % |
| Hybrid | 0 | 3 065 | 4 046 | 3 764 | −68,52 | <0,001 | 0,053 % |

Fri och PC64 gav exakt samma PCM. Hybrid sparade mindre och kom inte närmare JIT. Största uppmätta nivåskillnad per block var 0,72 dB för PC24 och högst cirka 0,001 dB för de andra. Ingen av varianterna översteg 1,0 i absolutvärde.

## Tid

Helrenderingarna kördes delvis parallellt med varandra och med andra jobb. Väggtiderna 63–87 sekunder ger därför ingen rättvis rangordning. Ett separat prov körde de första 160 raderna sekventiellt för varje variant med QueryPerformanceCounter runt spelarens anrop, två gånger per variant.

| Variant | Första provet, s | Andra provet, s | Medel, s |
|---|---:|---:|---:|
| Strict | 6,586 | 6,884 | 6,735 |
| Compact | 6,611 | 6,280 | 6,446 |
| PC24 | 6,594 | 6,525 | 6,560 |
| PC53 | 6,628 | 6,439 | 6,534 |
| PC64 | 6,347 | 6,522 | 6,435 |
| Fri | 6,164 | 6,208 | 6,186 |
| Hybrid | 6,459 | 6,389 | 6,424 |

De första sex kördes i tabellordning och sedan i omvänd ordning. Hybrid kördes sist. Skillnaden mellan Fri och Compact var cirka 4 % i medeltal, men två prov på en del av en låt räcker inte för att förutsäga prestanda på andra låtar eller processorer.

## Slutsats

Prova Fri som separat exportalternativ. Den vann på packad storlek och tid i detta urval. PC53 och PC64 har nära identiska felmått men skilde sig i 46 595 kanalvärden med en maximal absolut skillnad på 5,96 × 10⁻⁸. PC24 gav störst avvikelse utan att vinna storlek. Skillnaden från JIT behöver lyssningsbedömas, särskilt i andra låtar med självsvängande filter eller återkoppling. Ingen ändring av JIT, ordinarie export eller val av packvinnare ingår.
