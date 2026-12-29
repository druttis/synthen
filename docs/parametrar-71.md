# Parametrar som fungerar i både patchen och spelaren

**Förslag för diskussion.** Behåll `param` för absoluta värden och dagens `nparam` för befintlig DSP. Lägg till två kortformer för reglage där båda ändlägena ska gå att nå. Låt exportören välja hur värdena kodas. En enda befintlig typ av normaliseringsspegel räcker även när båda nya skalorna och äldre parametrar förekommer samtidigt.

Ingen ny syntax har införts. Exemplen märkta förslag är skisser. [DSP-hjälpen](dsp.md) beskriver vad som fungerar i dag.

## Vad ska musikern kunna göra?

I ett nytt panoreringsreglage ska mitten vara lätt att hitta. Vänster, mitten och höger ska motsvara exakt −1, 0 och +1. Om musikern i stället ska kunna skriva in varje helt procenttal, från −100 till 100, behövs minst 201 lägen. Med 129 lägen kan man nå mitten och båda ändlägena men måste hoppa över en del procenttal. Dagens fabriks-Pan använder redan heltal i procent. Behåll den upplösningen.

| Behov | Val | Vad DSP får |
|---|---|---|
| Alla procenttal i Pan | Befintlig `param pan "Pan" [-100, 100];` | `int` −100…100. Skriv `pan / 100.0` när andel behövs |
| Exakta binära steg och symmetriska ändlägen | Föreslagen `nparam i8` | `float` med 129 lägen från −1 till 1 |
| Mix från helt torr till helt våt | Föreslagen `nparam u8` | `float` med 129 lägen från 0 till 1 |
| Kontinuerlig tid i sekunder | Befintlig `param t "Time" [float 0.001, 4];` | Float32 i sekunder |
| Läge med namngivna alternativ | Befintlig `param mode "Mode" ["Note", "Hz", "Sync"];` | `int` 0, 1, 2 |

### Fem beslut för en parameter

1. **Lagring.** Vilka diskreta värden kan kontrollen representera? Ett osignerat byte kan rymma heltalet 255.
2. **Intervall.** Vilka av dem tillåter noden? Ett reglage kan begränsas till exempelvis 0…100.
3. **DSP-värde.** Är 100 ett heltal, en andel eller en tidsenhet? Enheten får inte bero på hur bred noddialogen är eller vad etiketten säger.
4. **Presentation.** Vad visar editorn? Text, enhet, antal decimaler och linjär eller logaritmisk rörelse ska kunna ändras utan att ändra ljudet.
5. **Export.** Ett konstant värde kan försvinna helt. En delad heltalskolumn kan bli en byte även om typen tillåter större tal. Reglerna för DSP-värdet gäller oavsett representation.

## Tre möjliga språkmodeller

| Modell | Exempel | Styrka | Kostnad eller risk |
|---|---|---|---|
| A. Dagens syntax och explicit DSP | `param pan "Pan" [-100, 100];` och `x = pan / 100.0;` | Fungerar nu. Fri enhet och full kontroll över formeln | Omvandlingen måste skrivas rätt. `pan / 100` ger heltalsdivision |
| B. Absoluta parametrar och två fasta normaliseringar | `nparam i8 pan "Pan";` | Korta deklarationer, exakta ändlägen, enhetliga steg | 129 lägen. `i8` anger behållaren, bara en del av den används |
| C. Fritt val av två intervall | `param i8 pan range -100, 100 as f32 -1, 1;` | Alla 201 procentsteg utan extra DSP-kod | Två enheter för startvärden, omvänd mappning, avrundningsregler och fler avkodare |

**Rekommendation.** Behåll A och pröva B som ett frivilligt tillägg. Vänta med C tills det finns återkommande behov som A och B gör svåra att uttrycka. En graf med hundra instanser kan ha nytta av omvandling vid start. En enstaka konstant kan vikas bort i alla tre modellerna.

### Förslag B i detalj

```text
param i8 transpose "Transpose" [-48, 48] = 0;
param u8 amount "Amount" [0, 255] = 128;
nparam i8 pan "Pan" [display 100, 2, "%"] = 0;
nparam i8 fine "Fine" [raw -32, 32] = 0.25;
nparam u8 mix "Mix" [display 100, 2, "%"] = 0.5;
```

Här markerar `raw` att gränserna avser råvärden. För normaliserade reglage anges standardvärde, sparat värde och liveändringar i DSP-enheter. Därmed betyder `fine` råvärde 16 med tillåtet intervall −32…32 och DSP-intervall −0,5…0,5. `mix` börjar på råvärde 64 och visas som `50.00%`. Utan `raw` gäller hela den normaliserade skalans intervall.

| Deklaration | Råvärden vid fullt intervall | DSP-värde | Steg |
|---|---:|---|---:|
| Befintlig bipolär `nparam` | −128…127 | raw / 128 | 0,0078125 |
| Befintlig unipolär `nparam` | 0…127 | raw / 128 | 0,0078125 |
| Föreslagen `nparam i8` | −64…64 | raw / 64 | 0,015625 |
| Föreslagen `nparam u8` | 0…128 | raw / 128 | 0,0078125 |

Föreslagen kvantisering är närmaste steg, halva steg från noll, därefter begränsning till deklarerat råintervall. Startvärden utanför motsvarande DSP-intervall avvisas. Begränsa liveändringar och återanvänd §70:s behandling av NaN. En smalare gräns ändrar aldrig divisorn. Visa det kvantiserade värdet, aldrig musens oavrundade position. Två decimaler i procent kan vara bättre än heltal när olika lägen annars skulle visa samma text.

**Kompatibilitet.** I dagens `nparam gain "Gain" [0, 2] = 1;` anges startvärdet i visningsenheter. DSP får 0,5 och högsta visade värde är 1,984375. Värdet 1/128 i en gammal bipolär parameter kan inte bevaras vid byte till /64. Tolka därför aldrig om gammal kod automatiskt. Den gamla syntaxen `param i8;` kan redan beteckna ett reglage med namnet i8. Känn igen ett typnamn enbart när ett separat variabelnamn följer.

### Om vi väljer fri mappning

För C skulle jag kräva ett strikt stigande råintervall [a, b], ändliga stigande målgränser [c, d] och en fast regel för gränser och avrundning. Returnera c och d exakt för ändpunkterna. Beräkna övriga värden som `c + (raw − a) × (d − c) / (b − a)` i en definierad ordning med Float64-mellansteg och en sista avrundning till Float32. Avvisa om två steg ger samma Float32 vid krav på återställbarhet. Vid inmatning väljs närmaste representerbara värde, med en uttrycklig regel för lika avstånd.

En multiplikation med en redan avrundad Float32-reciprok kan ändra ljudet. För 30 av 101 heltal 0…100 skiljer sig `f32(i × f32(1/100))` från `f32(i/100)`. Redan 5 ger 0,049999997 respektive 0,050000001. För 0…255 är motsvarande antal 126 av 256. För 64 och 128 är det noll. Provet kan upprepas med `struct.unpack('<f', struct.pack('<f', x))[0]` som f32 i Python. En avkodare måste verifieras mot rätt målformel, även om den ger rätt ändlägen.

## Så fungerar alternativen för verkliga noder

| Nod | Föreslaget beteende i editorn | Vad som styr ljudet |
|---|---|---|
| Oscillator | Visa samma Semitones i Note och Sync, gärna med notvärde som tillägg. I Hz visas frekvensreglaget | Behåll §70. Vid 120 BPM ger +12 och noll cent 4 Hz i Sync. Visa 1/8 bara när stämningen motsvarar det, annars exempelvis +7 st och +25 ct. Modulation ingår inte i etiketten |
| ADSR | Välj tid eller taktdel. Spara tidsvärde och taktval separat, även när ett fält döljs | I tidsläge sekunder. I synkläge `slag × 60.0 / BPM`. En åttondel vid 120 BPM är 0,25 s. Sustain är en nivå. Besluta separat om tempo följs under pågående steg |
| Pan | Visa −100…100 % för befintlig Pan. En alternativ binär pan kan använda B | Vid +1 % krävs A eller C. I B är första positiva steget 1,5625 % |
| Filter | Logaritmisk rörelse i Hz, korta val för LP, HP, BP och NOTCH | Dagens heltals-cutoff behåller steg i Hz. §70:s log gäller float. Vill man behålla heltal behövs logaritmisk rörelse även för heltalsreglage, sedan avrundning |
| Delay | Separata värden för samples, ms och takt. Visa det aktiva värdet och beräknad längd | Vid 48 kHz motsvarar 250 ms och en åttondel vid 120 BPM 12 000 samples. 96 000 samples ryms inte i u16. Kontrollera buffertgräns, återkoppling och avrundning i DSP |
| Gain | Procent eller dB från samma amplitud. Visa tystnad vid noll | För amplitud 0,5 visas ungefär −6,02 dB. En boost över 1 kräver annan skala eller float. DSP ska inte räkna logaritmer enbart för visningen |
| Egen nod | En vågformsväljare kan visa en pulsbredd eller ett brusreglage. Behåll värden och kablar vid växling | Ett dolt reglage är fortfarande ett reglage. En gren får tas bort först när DSP-kompilatorn kan bevisa det |

### Listor och beroenden

Korta listor fungerar redan som direktval i §70. Behåll enkel citerad lista för det vanliga fallet. Föreslagen utökning för återanvändbara namn och villkor, där siffrorna ger stabila sparade identiteter:

```text
enum Mode { Note = 0, Hz = 1, Sync = 2 }
param Mode mode "Mode" = Note;
param f32 hz "Frequency" [0.015625, 16384] [log] [when mode == Mode.Hz];
param i8 transpose "Transpose" [-48, 48]
    [when mode != Mode.Hz]
    [display mode == Mode.Sync ? sync_label(value, cents) : signed_st(value)];
```

`sync_label` och `signed_st` är exempel på möjliga presentationsfunktioner. Första steget kan begränsas till befintlig formatmall, namngivna val och `when`. Namn som `Mode.Hz` löser kollisioner mellan listor. Dubbla ID:n eller okända värden ska ge begripliga fel. Äldre listor behåller sina ordningsindex. Om man inför explicit numrering måste klickmappning och sparande använda ID, även vid ändrad visningsordning.

Föreslagen gräns för editoruttryck:

- Läs kvantiserat `value`, explicit `raw`, andra parametrars värden och eventuellt projektets BPM och samplingsfrekvens. Använd flyttalsdivision i presentationen. Begränsa djup, uppslag och textlängd. Ingen slump, ljudtråd, filåtkomst eller läsning av rösters tillstånd.
- Beräkna presentation direkt från värden, aldrig från andra formaterade strängar. Undvik cykler och beroenden av ritordning. Visa grundvärdet om exempelvis en tabell saknar index. För negativ transpose är `divisions[value]` inget säkert uppslag.
- Ett format är enkelriktat. Ett avrundat procenttal, `abs` eller samma text för flera toner har ingen entydig invers. Direktinmatning behöver en egen specificerad omvandling. Dölj inte anslutna signalportar och avbryt pågående drag om det aktiva reglaget döljs.

## Mätning av x87-kostnad

**Det behövs inte en ny tabell per typ.** Dagens [spelare](../src/export/player.asm) har tre vägar för signerade byte delade med 128. Den kan omvandla vid läsning, bygga en tabell med 256 värden eller bygga en Float32-spegel över hela patchströmmen. Tabellens index är ett bytevärde. Spegelns index är en position. Den skillnaden påverkar både kod och minne.

För B går det att återanvända den signerade /128-avkodaren för båda skalorna.

| DSP-värde | Byte i alternativ export | Efter läsning |
|---|---|---|
| Bipolärt s / 64 | s, tolkat som i8 | `fadd st0, st0` dubblar s / 128 |
| Unipolärt u / 128 | −u, tolkat som i8 | `fabs` ger positivt värde inklusive +0 och +1 |
| Tidigare nparam | Oförändrat signerat råvärde | Ingen korrigering |

Exempelvis representerar 0x80 äldre −1 eller ny unipolär +1 beroende på instruktionen vid lässtället. Alla instanser av samma fält använder samma regel. Ingen typflagga per värde behövs. Ett bipolärt fält utan +1 kan ibland även lagras som 2s och läsas utan dubblering. Ett unipolärt fält utan +1 kan läsas direkt. [Befintlig operandkod](../src/stack/x87/operands.rs) prövar redan absolutbelopp och [kompakt export](../src/export/compact_stack/operands/floats.rs) har ett begränsat fall med dubblering. Det här provet mäter fristående läsning. Extra instruktioner kan hindra sammanslagning med minnesaritmetik.

### Resultat i byte före länkning

En delad rutin, N instanser, K par av ett bipolärt och ett unipolärt värde i varje instans. Varje fält läses en gång i rutinen. Kod avser initiering och avkodning vid N = 32, K = 4. Totalsummorna inkluderar kod, konstanter och samtliga instansvärden. BSS avser extra minne när den aktuella strategin står ensam och ingår inte i totalsumman.

| Strategi | Kod | Konstanter | Värden | BSS | Totalt |
|---|---:|---:|---:|---:|---:|
| Float32 direkt | 23 | 0 | 1 024 | 0 | 1 047 |
| Omvandla varje byte direkt | 119 | 8 | 256 | 0 | 383 |
| En /128-tabell | 130 | 4 | 256 | 1 024 | 390 |
| Två tabeller | 135 | 8 | 256 | 2 048 | 399 |
| Gemensam /128-spegel | 93 | 4 | 256 | 1 024 | **353** |
| Spegel med kända alternerande fält | 104 | 8 | 256 | 1 024 | 368 |

| N × K | Float32 | Direkt byte | En tabell | Två tabeller | Gemensam spegel | Alternerande fält |
|---|---:|---:|---:|---:|---:|---:|
| 4 × 1 | **37** | 45 | 64 | 85 | 72 | 99 |
| 32 × 1 | 261 | **101** | 120 | 141 | 128 | 155 |
| 4 × 4 | 151 | 159 | 166 | 175 | **126** | 141 |
| 32 × 4 | 1 047 | 383 | 390 | 399 | **353** | 368 |
| 32 × 12 | 3 143 | 1 135 | 1 110 | 1 087 | 945 | **928** |

För 32 × 4 sparar en gemensam spegel 30 byte mot direkt omvandling och 46 mot två tabeller. Om samma spegel, skalfaktor och initiering redan finns i spelaren är marginalkostnaden lägre. För 32 × 12 vinner en specialiserad startloop med 17 byte. Den förutsätter att hela strömmen består av alternerande fält. En riktig patch har också opkoder, adresser och andra typer. Deras positioner kräver ytterligare information eller en annan layout. Den specialiserade raden visar ett gynnsamt fall, ingen allmän vinst.

Provet mäter varken cykler, komprimerad EXE eller en hel låt. Ingen Crinkler kördes. Ingen kandidat har lagts till i exportören. I en riktig låt bör konstantvikning göras först, därefter val av kodning för kvarvarande kolumner. Jämför summan över alla rutiner och räkna gemensam initiering en gång. För en ensam parameter med ett fåtal olika värden bör även en liten literalpool prövas.

### Reproduktion utan låtdata

NASM 3.02, `nasm -Werror -f win32`. Mät COFF-sektionernas längder, align=1. Lägg strömmen P först i .data, sedan Float32-konstanterna S = 1/128 och vid behov T = 1/64. Skriv inga konstanter för Float32-vägen. M ligger först i .bss. Initiering och läsningar ligger direkt efter varandra i .text. Anrop, RET, utmatning och gemensam spelarkod ingår inte. Använd inga opkoder i provströmmen.

För rad r och par j, båda nollbaserade, välj s = ((r + j) mod 129) − 64 och u = (128 − r + 3j) mod 129 med icke-negativ rest. Skriv antingen två little-endian Float32, två byte s och u eller för de två gemensamma /128-varianterna s och −u. Följande mallar visar exakt vilka instruktioner som räknas. Ersätt hakparentesernas symboliska offset med konstanter vid assemblering.

```nasm
; Ett omvandlingsblock. För direkt läsning utelämnas fstp.
movsx eax, byte [P+ecx]
push eax
fild dword [esp]
pop eax
fmul dword [S]
fstp dword [M+ecx*4]
```

- Float32 använder `fld dword [esi+4*i]` för fält i = 0…2K−1. Direkt byte använder blocket utan lagring med källa [esi+i], MOVSX och T för s, MOVZX och S för u.
- Tabeller börjar med `xor ecx, ecx`. I loopen används CL som källa med MOVSX och S för gemensam tabell. Två tabeller använder först MOVSX och T, sedan MOVZX och S med 1 024 byte extra destinationsoffset. Avsluta med `inc cl` och `jnz` tillbaka till första blocket. Läs med `movzx eax, byte [esi+i]` och `fld dword [M+eax*4+offset]`. En gemensam tabell kräver efterkorrigering enligt ovan.
- Speglar börjar med `xor ecx, ecx`. Gemensam spegel kör blocket ovan och `inc ecx`. För alternerande fält används först MOVSX och T, sedan MOVZX och S med +1 i källan och +4 i destinationen, följt av `add ecx, 2`. Avsluta båda med `cmp ecx, 2*N*K` och `jb` tillbaka till första blocket. Använd följande läsbas en gång per rutin.

```nasm
push ebp
mov ebp, esi
sub ebp, P
lea ebp, [M+ebp*4]
; Upprepa följande för varje fält, med aktuell konstant i.
fld dword [ebp+4*i]
; Bara gemensam spegel eller gemensam tabell behöver korrigering.
; Efter s används fadd st0,st0 och efter u används fabs.
; Återställ efter sista fältet i spegelvarianterna.
pop ebp
```

**Kontroll av värden.** Den rena storleksmätningen räknar bara laddningssekvenserna. I ett separat körbart Win32-prov med rust-lld och kernel32 lades FNINIT, anrop, returer och en Float32-lagring med pop efter varje avkodning till. Det håller x87-stacken balanserad. För N = 129 och K = 1, 4 och 12 täcktes varje tillåtet värde för varje fält. Alla sex strategier gav samma bitar som referensen `struct.pack('<ff', s/64, u/128)` för varje par. Totalt 18 körningar och 26 316 avkodade Float32-värden. Slutsatsen gäller de testade omvandlingarna, inte godtyckliga DSP-uttryck.

**Blandad ström.** Ett ytterligare Win32-prov använde en enda /128-spegel och 256 rader med tre fält. För r = 0…255 och t = r mod 129 skrevs byteföljden r, t − 64, −t modulo 256. Läs första fältet som tidigare nparam, dubblera det andra och ta absolutbeloppet av det tredje. Alla 768 Float32-värden matchade respektive referens bit för bit, inklusive båda tolkningarna av 0x80. Det går alltså att behålla den gamla avkodaren även när skalorna blandas.

## Genomförande om förslaget godkänns

| Del | Första ändring | Viktig kontroll |
|---|---|---|
| Parser och typning | Behåll beräkningstyperna `int` och `float`. Beskriv lagring, kvantisering och presentation separat | Gamla identifierare och listor fortsätter fungera. `param u8` ger heltalsaritmetik. `nparam u8` ger float |
| Projekt och delade noder | Spara kvantiserat DSP-värde under samma parameternamn. Behåll källkod och gamla typer vid inläsning | Redigering av enbart format får inte nollställa instanser. [Binding](../src/dsp/mod.rs) jämför i dag även Control. Skilj projektets redigeringsidentitet från jämförelse av körbar kod |
| Noddialog | Återanvänd samma presentationsmodell för egna noder, instrument och FX | Smala fönster, stora listor, dolda fält, Global Osc och livebyte utan förlorade värden |
| VM, JIT och stackspelare | Gemensam konvertering vid standardvärde, laddning och skrivning. Skicka färdig typad siffra till ljudtråden | Samma bitar vid förhandslyssning, liveändring och fast export. Ingen strängtolkning eller allokering per sample |
| x87 | Utgå från faktiska bitmönster efter vikning enligt [normalized](../src/stack/mod.rs). Kontrollera alla instanser i en delad rutin | Prova blandade gamla och nya skalor, signerad noll, full stack, fält som delas av flera läsare och en definition per rutin. Jämför hela stereoströmmen före storleksval |

### Vilka typer motiverar mer arbete?

- `i32` och `f32` kan bli kompatibla namn för befintliga typer. `i8`, `u8`, `i16` och `u16` som lagringsformat kan fortfarande räknas som `int` efter tecken- eller nollutvidgning. Ett projekt har redan skrivskyddade `uint16`-tabeller. Ett nytt namn får inte bryta dem.
- `u32` kräver beslut om jämförelser, konvertering och division. En Float32 som mellanled kan inte bevara alla heltal över 2²⁴. En separat exakt väg genom projekt och reglage behövs innan full bredd utlovas.
- `f16` skulle ge annan precision och kräva konvertering i x87-vägen. Mät först ett konkret fall där halvprecision förbättrar totalen.
- Med konventionen att teckenbiten ingår i heltalsdelen motsvarar /64 ett begränsat `q2.6` och osignerat /128 ett begränsat `uq1.7`. Fixpunktsaritmetik kräver dessutom regler för multiplikation, avrundning, mättnad och omslag. Två normaliserade reglagetyper kräver inget nytt aritmetiksystem.

## Beslut som återstår

1. Ska de två normaliserade kortformerna heta `nparam i8` och `nparam u8`, eller ska steget synas i själva deklarationen? Rekommendationen är kortformerna med ett uttryckligt `raw` vid begränsning.
2. Ska första versionen erbjuda villkorlig visning och namngivna val? Jag rekommenderar det före fria formatuttryck. Det räcker för exempelvis Hz kontra Sync i samma nod.
3. Ska fria mappningar prioriteras? Prova först ett verkligt fall där heltalsreglage plus explicit DSP ger mätbar merkostnad eller blir svårt att redigera.

Inget av dessa beslut är infört i språket. Ett lämpligt första kompatibilitetsprov är en egen nod med gammal /128, ny bipolaritet och ny unipolär skala samtidigt, jämförd mot explicit DSP. Då kan befintliga fabriksnoder lämnas orörda under utvärderingen.
