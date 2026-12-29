# Kostnad för stackrouting

I [fas 58](stack-ir-58.md) ökade antalet stacklänkar i Fluxerator från 18 till 35. Nettovinsten var 6 byte. Här undersöker vi varför. Inga ändringar i den ordinarie exporten ingår.

## Vilka signaler kräver routing?

Alla 45 STORE kommer direkt efter ett anrop som lämnar en signal på stacken. I samtliga fall har signalen minst en läsare som hämtar den ur minnet. Ingen av lagringarna beror på x87-gränsen eller på att signalen uttryckligen skyddats som ACTIVE eller Global. Tabellen räknar en lagring per signal även när flera FST läser den.

| Skriver | STORE | Läsare via minne |
|---|---:|---|
| DLL | 23 av 25 anrop | 16 OUT, 4 PAN, 1 VCF, 1 DLL, 1 FOP |
| FOP | 20 av 31 anrop | 11 VCF, 6 FST, 2 PAN, 1 DLL |
| VCO | 2 av 24 anrop | 1 FST, 1 FSTG |

Alla 17 LOAD matar FOP. Av dessa hämtar 14 ett resultat från ENV, varav nio även läses av FST. Två hämtar tidigare stackresultat från FOP respektive VCO som behövt lagras för FST respektive FSTG. En hämtar en plats utan skrivare i det analyserade segmentet. De tio EXCHANGE ligger före sju additioner och tre multiplikationer. Nio byter två redan levande operander och en följer på LOAD.

I den relativa varianten tar STORE och LOAD två byte var i patchen inklusive adressen. EXCHANGE tar en byte. Det ger 134 byte patchdata. De tre rutinerna tar 10, 10 och 3 kodbyte och deras relativa tabellposter ytterligare 6 byte. **Bruttokostnaden är 163 byte.** När en nod gör minnesåtkomsten själv tillkommer instruktioner och ofta adressoperander i stället.

## Vad kostar ett kontrakt?

Varje rad utgår från samma stackplan och flyttar angivna portar till minne för alla anrop som använder dem. Övriga anrop planeras om. Storlekar i byte utan Crinkler. Patchdata ingår i data. S/L/X räknar separata STORE, LOAD och EXCHANGE i patchströmmen.

| Fluxerator | Kod | Data | Totalt | Ändring | Patchdata | Länkar | S/L/X |
|---|---:|---:|---:|---:|---:|---:|---|
| §58 | 3 736 | 4 006 | 7 742 | 0 | 1 644 | 35 | 45/17/10 |
| DLL | 3 743 | 3 990 | 7 733 | −9 | 1 628 | 33 | 22/19/11 |
| FOP | 3 775 | 4 030 | 7 805 | +63 | 1 672 | 0 | 50/0/0 |
| VCO | 3 735 | 4 041 | 7 776 | +34 | 1 679 | 13 | 43/39/5 |
| ACC | 3 742 | 4 008 | 7 750 | +8 | 1 646 | 34 | 45/18/10 |
| Alla fyra | 3 777 | 3 953 | 7 730 | −12 | 1 597 | 0 | 0/0/0 |
| FOP multiplikation, andra ingången | 3 743 | 3 981 | 7 724 | −18 | 1 619 | 32 | 48/3/7 |
| FOP multiplikation, utgången | 3 739 | 3 982 | 7 721 | −21 | 1 620 | 32 | 31/20/8 |
| Båda dessa FOP-portar | 3 746 | 3 988 | 7 734 | −8 | 1 626 | 29 | 34/6/5 |
| DLL och andra ingången | 3 750 | 3 965 | 7 715 | −27 | 1 603 | 30 | 25/5/8 |
| **DLL och multiplikationens utgång** | **3 746** | **3 966** | **7 712** | **−30** | **1 604** | **30** | **8/22/9** |

De 23 separata DLL-lagringarna tar 46 patchbyte. När DLL själv lagrar resultatet sparar hela spelaren bara 9 byte. För FOP blir det dyrare att flytta hela definitionen till minne trots att just multiplikationens utgång lönar sig. Två enskilda förbättringar på 18 och 21 byte i samma gren ger tillsammans bara 8 byte.

I Beacon gav referensen 2 678 byte och 9 länkar utan separata routinganrop. Att flytta en definition i taget till minne gav 2 687 för ADSR, 2 698 för Mul, 2 691 för Mono Out och 2 688 för såväl Stereo In som Audio Out.

## Så gjordes mätningen

Utgå från 5943c98 och samma lokala filer, NASM och storleksmått som i §58. Jämför `stack-ir-relative-frequency.asm` från `--export-variants` med `--opcode-orders`. Den tillfälliga mätversionen körde endast stack-IR. Utan ingrepp i kontrakten var båda ASM-filerna byteidentiska med §58.

1. Följ `plan.before[pos]` och `plan.after[pos]` i `signal::segment`. Matcha varje logisk signal i samma segment mot `Call.inputs`, `outputs`, `reads`, `writes` och `pins`. Koppla anropet till `src.names[n]`. Räkna ett planeringspass per låt eftersom kompilatorn provar flera layouter och opkodordningar. Stäm av mot OP_ROUTE i färdig ASM.
2. Begränsa `keep(pc)` i `signal::lower` efter gallringen av oanvändbara portar. Kräv även att definitionen eller paret (definition, pc) inte ingår i provets mängd av uteslutna portar. Behåll befintlig hantering av operandpar, bindning och validering. Numren nedan gäller enbart den uppmätta exporten.
3. Prova samtliga 16 delmängder av VCO (2), FOP (3), DLL (6) och ACC (10). Prova även FOP-positionerna 2, 3, 5, 9, 10, 12, 16, 17 och 33 var för sig. Kombinera de två bästa enskilda ändringarna med varandra och med DLL. Kontrollera närliggande kombinationer. Den minsta uppmätta varianten uteslöt definition 6 och position 12 i definition 3. Sökningen över enskilda portar är inte uttömmande.
4. Kontrollera att stack-IR är aktiv. Assemblera med `nasm -Werror -w-label-orphan -f win32` och separera instruktioner från data enligt §52.4. Jämför komplett stereo med `tests/support/render.asm`, `-DTIME_RENDER` och `-DSINGLE_RENDER`.

## Slutsats och ljudkontroll

Av 51 uppmätta varianter för Fluxerator och sex för Beacon, inklusive referenserna, blev bästa Fluxerator-provet 7 712 byte. Det har 1 288 instruktioner, 5 981 400 byte BSS, 29 instrumentlänkar och en FX-länk. Alla 47 747 368 PCM-byte från den fullständiga stereorenderingen matchade §58. Övriga förändrade kontrakt storleksmättes enbart. Ingen manuell lyssning gjordes.

Nästa försök bör väga varje ports kod och data tillsammans och mäta om efter varje antagen ändring. Behåll §58 som kandidat. Beacon visar varför en ovillkorlig ändring kan göra andra låtar större. Avståndet till originalets 4 531 byte är fortfarande 3 181 byte, varav 2 312 i maskinkod och 869 i data. Enbart färre routinganrop kan därför förklara en liten del av skillnaden.
