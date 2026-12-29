# Var finns de återstående 1 252 kodbytena?

**Noderna står för 915 byte (73 %) och resten av spelaren för 337 byte.** VCO har gått om DLL som största enskilda nodskillnad. VCO, ENV, DLL och OUT står tillsammans för 732 byte, drygt 58 % av hela skillnaden. Initiering, sekvensering och rendering ligger kvar på samma 600 byte som i [§60](instruktioner-60.md).

## Samtliga definitioner

Varje storlekskolumn visar statiskt antal instruktioner / byte. Differensen är Synthen minus originalet. Varje rutin räknas en gång oavsett hur många instanser som använder den.

| Rutin | 4klang | Synthen §68 | Extra byte |
|---|---:|---:|---:|
| VCO | 90 / 234 | 179 / 454 | +220 |
| ENV | 46 / 116 | 112 / 306 | +190 |
| DLL | 72 / 199 | 126 / 369 | +170 |
| OUT | 24 / 50 | 67 / 202 | +152 |
| FST | 16 / 51 | 43 / 134 | +83 |
| VCF | 40 / 108 | 65 / 181 | +73 |
| PAN | 7 / 16 | 19 / 58 | +42 |
| FOP | 43 / 75 | 38 / 105 | +30 |
| FLD | 7 / 21 | 9 / 29 | +8 |
| ACC | 18 / 49 | 12 / 46 | −3 |
| FSTG | 21 / 70 | 7 / 20 | −50 |
| **Noder** | **384 / 989** | **677 / 1 904** | **+915** |
| Övrig spelare | 164 / 445 | 219 / 782 | +337 |
| **All kod** | **548 / 1 434** | **896 / 2 686** | **+1 252** |

Det finns 35 direkt intilliggande par av `fstp dword [ebx]` och `fld dword [ebx]` i noderna. De kostar 140 byte fördelade på VCO 68, DLL 24, ENV 20, FOP 16, OUT 8 och VCF 4. Flera behövs för rätt Float32-resultat enligt [§67](livslangd-67.md). Även om alla par vore gratis skulle 152 byte av VCO-skillnaden återstå.

OUT visar varför rutinernas storlek behöver tolkas i sitt sammanhang. Originalets OUT skalar och lagrar fyra värden via EDI och flyttar pekaren med SCASD. Synthen har en gren för slutmixen som nollställer två ackumulatorer och klipper båda kanalerna. Den vägen upptar 79 byte från offset 28 till strax före 107, inklusive hoppet till den gemensamma lagringen. Den andra vägen summerar sändningar och skalar signalerna. Att flytta slutmixen till spelaren skulle också flytta kostnaden.

## Övrig spelare

| Del | 4klang | Synthen §68 | Extra byte |
|---|---:|---:|---:|
| DSP-hjälpare och parameteromvandling | 61 / 157 | 41 / 100 | −57 |
| Dispatch inklusive ACTIVE och END | 11 / 32 | 22 / 59 | +27 |
| LOAD, STORE, EXCHANGE | 0 / 0 | 10 / 23 | +23 |
| Initiering, sekvensering och rendering | 92 / 256 | 146 / 600 | +344 |
| **Summa** | **164 / 445** | **219 / 782** | **+337** |

Originalets hjälpare är slump 7/30, vågformning 27/61, TransformValues 15/36 och ENVMap med Power 12/30. Synthen har vm_round 3/5, vm_fract 6/20, vm_sin 14/30 och vm_exp2 18/45. Synthen bygger dessutom normaliseringsspegeln i initieringen (36 byte). Därför är hela differensen för hjälparna ingen fristående vinst. Dispatch i Synthen består av node_end 1/1, vm_run 1/5, vm_next 8/25 och node_active 12/28. Routing består av LOAD 4/10, STORE 4/10 och EXCHANGE 2/3.

Originalets UpdateInstrument 20/63, RenderVoices 16/45 och render 56/148 jämförs tillsammans med följande fyra rutiner eftersom arbetsfördelningen skiljer sig.

| Synthen | Instruktioner | Byte |
|---|---:|---:|
| _synthen_render | 30 | 128 |
| render_section | 15 | 67 |
| seq_send | 7 | 30 |
| seq_render | 94 | 375 |
| **Summa** | **146** | **600** |

### Inuti seq_render

Offset i decimal från rutinstart. Slutoffset ingår inte. Dessa byte ingår redan i tabellen ovan.

| Intervall | Uppgift | Instruktioner | Byte |
|---|---|---:|---:|
| 0–86 | Rad, pattern, noter och OFF | 26 | 86 |
| 86–124 | Radlängd med bråkrest | 6 | 38 |
| 124–145 | Nollställning och spårpekare | 7 | 21 |
| 145–201 | Röststatus, gate, trigger, not och anrop | 15 | 56 |
| 201–227 | Summera stereoparet | 6 | 26 |
| 227–283 | Nästa röstplats, kontroll av ogiltiga värden, FX-sändning och spårloop | 16 | 56 |
| 283–338 | Initiera och anropa FX | 9 | 55 |
| 338–375 | Skriv stereo, avancera sample och rad | 9 | 37 |

## Nästa mätprov

Pröva först kortare adresser i sekvenseraren för låtar med en röst per spår. I seq_render finns elva absoluta minnesoperander för frame-fälten och sex för seq_row och seq_fraction. Exempelvis tar de tre paren MOVZX och MOV för gate, trigger och not tillsammans 30 byte. De tre lagringarna kostar sex byte vardera med absolut adress och tre med basregister och kort displacement. En gemensam bas kan också användas vid mix och FX. Undersök EBX under sampleloopen där röstindex är noll. Kontrollera alla anrop, registerbyten och hoppavstånd och räkna in kostnaden att sätta upp basen. Behåll radtiming, röststatus, Float32-summor och kontroller av ogiltiga värden. Mät nettot med full stereojämförelse mot §68 innan något införs. Ingen besparing är verifierad här.

## Reproduktion och avstämning

Använd originalets lokala 4klang.asm och 4klang.inc med `-DUSE_SECTIONS` samt [§68](livslangdsoptimering-68.md) från den lokala §62-importen, `stack-compact-relative-frequency`. Assemblera utan uppspelningsvärd med `nasm -Werror -w-label-orphan -f win32 FIL.asm -l FIL.lst -o FIL.obj`. Följ §60 för COFF-symboler, OP-alias och `ndisasm -b 32`. Slå samman VCO:s fyra sektioner och undanta 46 byte konstanter, kontrollord och tabell i Synthens kodsektion. Kontrollera att avkodade längder täcker varje intervall exakt.

2 686 kodbyte och 3 790 databyte ger 6 476 mot originalets 1 434 och 3 097, totalt 4 531. Hela skillnaden är 1 252 + 693 = 1 945 byte. Mätningen avser lagrad maskinkod före länkning. Exportören och låtarna är oförändrade. Ingen packning eller ljudjämförelse gjordes i denna mätning.
