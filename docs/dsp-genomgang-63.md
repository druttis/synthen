# Från 4klang via DSP till x87

**Sju lokala kodprov minskade Fluxerator från 7 237 till 6 866 byte före packning.** De gav samma stereo som [§62](avrundning-62.md). Alla sju går att uttrycka som val av instruktioner eller analys i kompilatorn. Inget av proven krävde en ny funktion i DSP-språket. Ordinarie export och import är oförändrade.

## Var koden ligger

Tabellen räknar instruktionsbyte. Kolumnen Prov avser alla sju ändringar samtidigt. Samma avgränsning som i [§60](instruktioner-60.md) används för båda syntarna. Originalets VCO inkluderar de tre separata vågformernas kod. Generella hjälprutiner räknas utanför noderna.

| Rutin | 4klang | §62 | Prov | Sparat mot §62 |
|---|---:|---:|---:|---:|
| VCO | 234 | 623 | 502 | 121 |
| DLL | 199 | 583 | 463 | 120 |
| ENV | 116 | 386 | 344 | 42 |
| OUT | 50 | 244 | 204 | 40 |
| VCF | 108 | 215 | 193 | 22 |
| FOP | 75 | 119 | 107 | 12 |
| FST | 51 | 118 | 112 | 6 |
| FSTG | 70 | 24 | 20 | 4 |
| PAN | 16 | 60 | 58 | 2 |
| FLD | 21 | 31 | 29 | 2 |
| ACC | 49 | 46 | 46 | 0 |
| **Noder** | **989** | **2 449** | **2 078** | **371** |
| Övrig kod | 445 | 782 | 782 | 0 |
| **Kod** | **1 434** | **3 231** | **2 860** | **371** |
| Data | 3 097 | 4 006 | 4 006 | 0 |
| **Totalt** | **4 531** | **7 237** | **6 866** | **371** |

Efter proven återstår 2 335 byte till originalet. Av dessa ligger 1 089 i noderna, 337 i övrig kod och 909 i data. En del funktioner är placerade på olika ställen i spelarna. Till exempel begränsar originalet slutmixen i renderaren medan Synthen gör det i OUT.

## Isolerade prov

Varje enskild rad utgår från samma §62-fil. Totalen inkluderar 4 006 databyte. Instruktionsantalet gäller hela spelaren utan värd. Storleksskillnader kan samverka genom hopplängder. Kombinationen mättes därför separat.

| Ändring | Instruktioner | Kod | Totalt | Sparat |
|---|---:|---:|---:|---:|
| §62 | 1 142 | 3 231 | 7 237 | – |
| Direkta x87-minnesoperander | 1 075 | 3 097 | 7 103 | 134 |
| Gemensamt index för två små arrayer | 1 107 | 3 151 | 7 157 | 80 |
| Min/max med FCMOV | 1 108 | 3 163 | 7 169 | 68 |
| Booleska uttryck i register | 1 120 | 3 183 | 7 189 | 48 |
| Läsposition i register genom wrap | 1 130 | 3 211 | 7 217 | 20 |
| Nolltest direkt på Float32-bitar | 1 136 | 3 219 | 7 225 | 12 |
| Behåll redan avrundat värde med FST | 1 138 | 3 222 | 7 228 | 9 |
| **Alla sju** | **962** | **2 860** | **6 866** | **371** |

### 1. Direkta minnesoperander

4klang använder ofta en minnesoperand direkt i aritmetiken. I Synthen ligger 67 laddningar direkt före en operation som förbrukar dem. Ersätt exempelvis `fld dword [adress]` följt av `fmulp st1, st0` med `fmul dword [adress]`. Det sparade två byte per träff i tio definitioner. Fördelningen var 31 multiplikationer, 23 additioner, åtta subtraktioner och fem divisioner.

Detta omfattar även 18 omladdningar från Float32-temporären. Den föregående lagringen finns kvar och utför fortfarande avrundningen. En generell implementation behöver kontrollera operandordning, hoppmål, stackkontrakt och hantering av NaN inklusive signalerande NaN när minneskällan kan innehålla sådana. Begränsa första versionen till sammanhängande säkra par.

### 2. Loopindex och gränser

Originalets DLL stegar en arbetspekare mellan tapparna. Importen i `tools/import_4klang.py` lagrar index och dämpat värde i varsin åttaplatsarray. Samma loopräknare används fem gånger i dessa arrayer. För detta prov är den noll från början, ökas med ett och är alltid 0–7 i loopkroppen. ECX är ledigt mellan längdkontrollen och loopslutet. Beräkna summan av arraybas och räknare en gång där. Använd ECX för de fem åtkomsterna. Läs och skriv heltalsindex via EAX och lagra dämpningen direkt med FSTP.

De fem separata kontrollerna mot 8 kan då utgå. Båda kontrollerna mot 59 684 för själva ljudbufferten, tabellkontrollen, tappgränserna och kontrollen av redigerade längder är kvar. Inför endast motsvarande optimering med bevisat intervall, oförändrat index, giltig registerlivslängd och rätt bas i samtliga instanser.

### 3. Villkorliga x87-flyttar

Elva min/max-uttryck i ENV, VCO och OUT har bevisat numerisk vänsteroperand i detta underlag. Med höger i ST0 och vänster i ST1 jämförs de med FUCOMI. För max väljer FCMOVBE vänster vid mindre, lika eller oordnat. För min gör FCMOVNB och FCMOVU motsvarande val vid större, lika eller oordnat. Avsluta med `fstp st1`. Detta behåller vänster vid lika värden inklusive olika tecken på noll. Om vänster själv kan vara NaN behövs ytterligare hantering. Behåll då tidigare kod tills detta kan styrkas.

### 4–7. Villkor och levande värden

- För VCO:s `fm || (t && g)` används AND på två kanoniska 0/1-ord, OR med en byte och ett nollhopp. FOP:s test av gate eller aktivitet använder Float32-värdets magnitudbitar och gate direkt i ett register före SETNZ. Det sparar 40 respektive 8 byte. En generell omvandling behöver bevara utvärderingsordning och sidoeffekter.
- DLL:s läsposition får ligga kvar i EAX genom addition, jämförelse, kort hopp och eventuell subtraktion. Även det följande testet använder EAX. Säkerhetskontrollen efter subtraktionen behålls. Vinsten är större än i det tidigare isolerade wrap-provet eftersom också nästa jämförelse ingår.
- När ett Float32-värde enbart jämförs med noll kan MOV och ADD av registret med sig självt testa magnitudbitarna. Båda nollorna är falska, NaN är sant. Provet omfattar VCO, ENV, VCF och FSTG.
- Tre värden i ENV efter min/max och ett i VCO efter vm_fract är redan avrundade. Där ersattes direkt intilliggande FSTP och FLD till samma plats med FST. Om ST0 fortfarande har extra precision måste omladdningen behållas.

## Vad importen gör annorlunda

| Definition | Iakttagelse och följd |
|---|---|
| VCO | Originalet delar hjälpare för brus och vågformning. Importen har egen brusberäkning, sparat frekvenssteg och extra gränser för formparametern. Mät först enklare villkor och minnesoperander. En ny vågformningsfunktion kräver separat kontroll av nollnämnare och avrundning. |
| DLL | Båda läser 16-bitars fördröjning och avrundar chorus-offset med FISTP. Skillnaden ligger bland annat i arraylayout, kontroller och registeranvändning. Ingen ny modulooperation behövs för den observerade wrappen. |
| ENV | Originalet testar tillstånd i AL och använder villkorliga flyttar. Importen delar även huvudaktivitet, release och fjärrmodulering mellan noder. Behåll tidpunkten för sista aktiva samplet. |
| OUT | Originalet lagrar per röst. Synthen ackumulerar sändningar och begränsar huvudmixen i samma rutin. FCMOV kan korta befintliga min/max utan att ändra var klippningen sker. |
| VCF | Originalet återanvänder filtertillstånd på stacken och väljer utgång med flaggor. Importen lagrar lo, band, hi och q. Sammanslagning av uttrycken kan annars förlora mellanavrundningar. |
| FOP | Originalet manipulerar signalstacken direkt. Importen löser XCH i grafen och använder en aktivsignal vid LOADNOTE. Den senare står för det prövade booleska uttrycket. |
| FST | Originalet kan skriva direkt till en modulationsadress. Importen skiljer framåtkoppling, återkoppling och föregående sample. Tre liknande multiplikationer ligger på olika kontrollvägar. |
| FSTG | Importen hanterar en begränsad global destination. Den kortare rutinen innebär inte stöd för samtliga originaldestinationer. |
| PAN | Originalet behåller insignalen på stacken. Importens två utgångar beräknas var för sig. Att härleda den andra med subtraktion kan ändra Float32-resultatet. |
| FLD | Originalet skalar ett parametervärde och adderar modulation. Den importerade aritmetiken behöver ingen ny primitiv. |
| ACC | Originalet summerar över instrument. Synthen läser färdig mix eller sändningar. Summeringsarbetet ligger delvis utanför noden. |

## Verifiering och prioritering

Använd den lokala §62-importen och `stack-compact-relative-frequency.asm` enligt [§62](avrundning-62.md). Följ aktiva instruktioner i originalets NASM-listning med USE_SECTIONS. Jämför dem med generatorerna i `tools/import_4klang.py` och motsvarande OP_4K-alias. Prova ändringarna ovan på lokala kopior av nodkoden före assemblering med `nasm -Werror -w-label-orphan -f win32`. Dela upp kod och data enligt §60. Inga ändringar i parametrar, tabeller eller spelarkod utanför noderna.

Samtliga sju enskilda prov och den fullständiga kombinationen gav samma 47 747 368 PCM-byte som §62 vid full rendering med `tests/support/render.asm`, `-DTIME_RENDER` och `-DSINGLE_RENDER`. Ingen manuell lyssning eller tidsjämförelse. Resultaten gäller denna låt. De lokala ingreppen bevisar inte generell korrekthet.

Börja med direkta minnesoperander och min/max med bevisade gränser. Båda kan bedömas lokalt och täcker flera definitioner. Nästa större steg är intervallanalys och registeranvändning för loopar. Behåll nuvarande kod som referens och pröva varje regel med egna noder, flera instanser, randvärden och bitidentisk stereo före införande.
