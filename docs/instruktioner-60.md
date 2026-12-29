# Var ligger de extra 2 312 kodbytena?

Avståndet mellan originalets 4klang och [minsta provet i §59](routing-59.md) är 3 181 byte för Fluxerator före packning. Maskinkoden står för 2 312 byte och data för 869. **De elva nodrutinerna står för 1 907 extra kodbyte.** DLL, VCO och ENV står tillsammans för 1 438 byte, cirka 62 % av hela kodskillnaden.

## En rutin per definition

Varje kolumn visar antal x86-instruktioner och antal byte. Differensen gäller §59 jämfört med originalet. §58 är den ordinarie stack-IR-varianten. §59 är ett lokalt mätprov.

| Rutin | 4klang antal / byte | §58 antal / byte | §59 antal / byte | Skillnad i byte |
|---|---:|---:|---:|---:|
| DLL | 72 / 199 | 315 / 854 | 317 / 861 | +662 |
| VCO | 90 / 234 | 262 / 677 | 262 / 677 | +443 |
| ENV | 46 / 116 | 161 / 449 | 161 / 449 | +333 |
| OUT | 24 / 50 | 95 / 279 | 95 / 279 | +229 |
| VCF | 40 / 108 | 79 / 220 | 79 / 220 | +112 |
| FST | 16 / 51 | 39 / 118 | 39 / 118 | +67 |
| PAN | 7 / 16 | 19 / 65 | 19 / 65 | +49 |
| FOP | 43 / 75 | 43 / 119 | 43 / 122 | +47 |
| FLD | 7 / 21 | 10 / 31 | 10 / 31 | +10 |
| FSTG | 21 / 70 | 11 / 28 | 11 / 28 | −42 |
| ACC | 18 / 49 | 12 / 46 | 12 / 46 | −3 |
| **Noder** | **384 / 989** | **1 046 / 2 886** | **1 048 / 2 896** | **+1 907** |
| Övrig kod | 164 / 445 | 240 / 850 | 240 / 850 | +405 |
| **Alla instruktioner** | **548 / 1 434** | **1 286 / 3 736** | **1 288 / 3 746** | **+2 312** |

I originalets VCO ingår huvudrutinen på 182 byte och separata puls-, triangel/såg- och sinussektioner på 13, 19 och 20 byte. Slump, vågformning och potens ligger bland hjälprutinerna. FOP har exakt lika många instruktioner i originalet och §59 men instruktionerna tar olika mycket plats. Ändringen från §58 till §59 kostar 7 kodbyte i DLL och 3 i FOP. De 40 sparade databytena ger nettovinsten på 30 byte.

### Utanför noderna

| Funktion | 4klang antal / byte | §59 antal / byte | Skillnad i byte |
|---|---:|---:|---:|
| DSP-hjälprutiner och parameteromvandling | 61 / 157 | 62 / 168 | +11 |
| Dispatch inklusive ACTIVE och END där de finns | 11 / 32 | 22 / 59 | +27 |
| Separata LOAD, STORE och EXCHANGE | 0 / 0 | 10 / 23 | +23 |
| Initiering, sekvensering och rendering | 92 / 256 | 146 / 600 | +344 |
| **Summa** | **164 / 445** | **240 / 850** | **+405** |

Originalets fyra hjälpsektioner är slump (30), vågformning (61), TransformValues (36) och ENVMap med Power (30). Synthen har vm_round (5), vm_to_int (61), vm_fract (20), vm_sin (30) och vm_exp2 (52). Synthen har även kod för normaliseringsspegeln i initieringen. I den sista raden före summan ingår _synthen_render (128), render_section (67), seq_send (30) och seq_render (375) jämfört med originalets UpdateInstrument (63), RenderVoices (45) och render (148).

## Instruktionsmönster

Varje instruktion tillhör exakt en grupp, läst från vänster i tabellen. Alla tal är byte. De två första kolumnerna avser specifika instruktionsföljder i Synthen. Kostnaden för samma funktion i originalet kan ligga i andra grupper eller i hjälprutiner.

| Rutin §59 | Float32 | Norm | Int/CW | Villkor | x87 minne | x87 övrigt | Övrigt |
|---|---:|---:|---:|---:|---:|---:|---:|
| DLL | 60 | 98 | 188 | 134 | 141 | 110 | 130 |
| VCO | 104 | 84 | 48 | 102 | 155 | 116 | 68 |
| ENV | 32 | 84 | 18 | 104 | 102 | 72 | 37 |
| OUT | 24 | 56 | 0 | 44 | 105 | 40 | 10 |
| VCF | 16 | 28 | 0 | 34 | 89 | 26 | 27 |
| FST | 0 | 0 | 0 | 23 | 36 | 8 | 51 |
| PAN | 0 | 28 | 0 | 0 | 15 | 4 | 18 |
| FOP | 12 | 0 | 14 | 24 | 37 | 12 | 23 |
| FLD | 0 | 14 | 0 | 0 | 5 | 2 | 10 |
| FSTG | 4 | 0 | 0 | 2 | 17 | 2 | 3 |
| ACC | 0 | 0 | 0 | 7 | 35 | 0 | 4 |
| **§59 noder** | **252** | **392** | **268** | **474** | **737** | **392** | **381** |
| **4klang noder** | **0** | **0** | **7** | **172** | **304** | **206** | **300** |

- **Float32** omfattar 63 par av direkt intilliggande `fstp dword [ebx]` och `fld dword [ebx]`. De avrundar via minne. Att ta bort dem kan ändra ljudet.
- **Norm** omfattar 28 läsningar i sju definitioner. Varje läsning använder `mov eax,esi` (2), `sub eax,patches_data` (5) och `fld dword [normalized+eax*4+offset]` (7). Originalets elva noder anropar TransformValues och kan därefter använda korta adresser via EDX. Anropen och de korta läsningarna ingår i nodernas storlekar. Hjälprutinen räknas en gång.
- **Int/CW** omfattar FILD, FISTP och FLDCW. Villkor omfattar jämförelser, TEST, hopp inklusive ovillkorliga hopp, LOOP, SETcc och FCMOVcc. Resterande x87-instruktioner delas efter om operanden har en minnesadress. Övrigt omfattar bland annat adressberäkning, heltalsaritmetik, CALL och RET.

### De största skillnaderna

**DLL.** 4klang läser ett 16-bitars fördröjningsvärde med MOVZX, hämtar index i EAX och använder ADD, CMP, JL och SUB för den modulerade läspositionen. Synthen läser också ett 16-bitars värde. Däremot går flera indexberäkningar via x87. Ett exempel är FILD av index och offset, FADDP, FISTP till ett temporärt 64-bitarsord, FILD av det låga ordet och FISTP till arbetsminnet. Enbart de 45 FILD, 24 FISTP och två FLDCW i DLL tar 120 + 56 + 12 byte. Dessutom finns gränskontroller och kod som omvandlar jämförelser till numeriska värden och testar dem igen. De 188 bytena inkluderar även nödvändiga konverteringar.

**VCO.** 26 avrundningspar och sex normaliserade läsningar tar tillsammans 188 byte. Originalet använder bland annat FADD direkt mot minnet och anropar separata hjälprutiner för brus och vågformning. I Synthen ligger delar av motsvarande arbete inne i VCO. VCO-radens differens påverkas därför även av var koden ligger.

**ENV.** Originalet testar tillstånd i AL, använder villkorliga x87-flyttar och anropar ENVMap från tre ställen. Synthen har bland annat en följd med FILD, FLDZ, FUCOMIP, FSTP och två hopp för ett nolltest. Sex normaliserade läsningar och åtta avrundningspar kostar 116 byte tillsammans.

**OUT.** Synthen innehåller både sändningar och begränsning av stereoutgången. Varje kanal har två steg med FUCOMI, paritetstest, hopp och FXCH för min/max. Originalet gör klippningen i renderingsloopen. Att flytta motsvarande kod mellan rutiner ändrar radfördelningen.

## Nästa mätning

Prova först att beräkna adressen till de normaliserade parametrarna en gång per anrop och återanvända den inom rutinen. De 392 bytena är bruttokostnaden. Räkna även nya registerflyttar och sparade register, särskilt i DLL och VCO. Jämför sedan separat en heltalsväg för index, jämförelser och wrap i DSP-kompilatorn med bibehållna gränskontroller och heltalsregler. Båda försöken behöver full PCM-jämförelse mot samma Synthen-export. Ingen besparing är verifierad i den här fasen.

## Mätmetod

Använd originalets lokala 4klang.asm och 4klang.inc med USE_SECTIONS samt Fluxerator-58.asm och Fluxerator-59.asm enligt §58–59. Assemblera utan uppspelningsvärd med `nasm -Werror -w-label-orphan -f win32 FIL.asm -l FIL.lst -o FIL.obj`. Läs COFF-sektioner med kodflagga och dela vid symbolerna för rutinstart. Originalets VCO-sektioner räknas tillsammans. I Synthen anger OP_4K- och OP_ROUTE-alias vilken node_N som hör till respektive rutin. Hoppa över skalvärde, kontrollord, vm_one och relativ tabell i kodsektionen, sammanlagt 46 byte per Synthen-objekt.

Avkoda intervallen med `ndisasm -b 32`. Använd avståndet till nästa instruktionsstart eller intervallslutet som längd, även när hexkoden upptar flera rader. Räkna enbart lagrade instruktioner. Kontrollera summorna mot §52, §58 och §59. Jämförelsen gäller utrymme före länkning. Den mäter varken exekveringstid eller ljudlikhet mellan två olika syntmotorer.
