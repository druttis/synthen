# Storlek först vid export

Exporten använder x87 utan framtvingade Float32-avrundningar av mellanresultat. Detta gäller skript, VM-operatorer, avkodade potenser, exp2, fract och monomixning i sequencern. Allt som ligger kvar på x87-stacken kan behålla extra precision. Tillstånd, signalplatser i minnet och slutlig stereo lagras fortfarande som Float32. Uttryckliga heltalskonverteringar och DSP-funktioner behåller sin funktion. JIT och referens-VM är oförändrade.

En full stack vid fract kräver tillfällig 80-bitars lagring. Vid exponentiell parameteravkodning räknas även signaler under anropet in i registerbudgeten. Logiska test kontrollerar registret direkt med FXAM. Kontrollord behövs fortfarande för exempelvis floor och heltalsdivision i låtar som använder dem.

## Fluxerator-shared

44 100 Hz, 5 968 421 stereosampel. Snabb ASM med samma fasta länkningar som [tidigare mätning](x87-precision-93.md).

| Byte | Tidigare Strict | Tidigare Compact | Ny export |
|---|---:|---:|---:|
| .text | 3 282 | 3 071 | 3 082 |
| .data | 3 824 | 3 824 | 3 824 |
| INSTANT | 4 069 | 4 059 | 4 052 |
| SLOW | 3 786 | 3 772 | 3 769 |

Den nya snabbexporten använder 11 byte mer maskinkod än tidigare Compact men vinner 3 byte med SLOW. Fas 93:s Fri var ett partiellt experiment med kvarvarande avrundningar.

Minsta EXE med Crinkler 3.0b, --optimize-calls --outline --size-budget 24 gav **3 637 byte**. Av 56 byggen kördes två helrenderingar, för snabbexporten och minsta kandidaten. Vinnaren använde vm-plain-loads-dec-inline-ret, datalayout och FAST med HASHTRIES 1, HASHSIZE 64 och ORDERTRIES 100. Inget bygge misslyckades. Sökningen är inte uttömmande. Resultatet gäller denna sökning och ska inte tillskrivas precisionsändringen ensam.

NASM-förbehandling av snabbexport och vinnare visade noll flyttalsskrivningar till [ebx] för mellanavrundning och noll FLDCW. Den installerade CLI-versionen gav samma ASM med och utan --compact. Packaren kontrollerar fullständig, ändlig stereo och förkastar helt tyst utdata om referensen har ljud. Ljudlikhet har inte utvärderats.
