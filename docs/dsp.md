# DSP Code

Kortkommandon i editorn

- F1 visar hjälpen. F1 eller Esc återgår till utkastet.
- Ctrl+A markerar allt, Ctrl+V klistrar in och Ctrl+Z ångrar en ändring.
- Ctrl+Enter kompilerar utkastet. Esc i editorn avbryter.
- Enter i nodens namnfält bekräftar namnbytet och Esc avbryter det.
- Shift + högerklick på nodrubriken växlar mellan Voice och spårlokal Global.
- F2 från FX återgår till Tracker. F4 öppnar FX.
- F12 stoppar uppspelningen och rensar returer.

## Delade nodtyper

Dubbelklicka på en nod. Reglagen styr den valda instansen. Namnet i rubriken gäller hela typen.

**Edit DSP** öppnar den gemensamma koden för alla instanser i projektet. **Apply** validerar alla berörda patchar innan ändringen genomförs. Om en kabel skulle förlora sin port får du ett fel och ändringen avbryts. Varje nod behåller sina kompatibla reglagevärden och egna kopplingar.

- **Instances** anger antalet noder som delar typen. En patch som spelas på flera spår räknas en gång.
- **Make Unique** flyttar bara den valda noden till en egen typ. Knappen är inaktiv om typen redan har en enda instans.
- **Shared code** räknar andra typer med samma normaliserade DSP. Två typer med fem respektive tre noder visar båda **1 x Shared code**. De kan dela kod vid export men redigeras var för sig. Indikatorn döljs när inga andra typer har samma kod.

Om du ändrar Osc och sedan drar ut ytterligare en Osc används projektets definition. **Project** innehåller även egna varianter. Så länge det finns minst en instans finns typen kvar. Fabriksbiblioteket på disk påverkas inte. **Code** skapar alltid en ny typ när du godkänner ett nytt utkast, även om koden är identisk. Det går också att högerklicka på en typ under **Project** och välja **Edit All Instances**.

## Portar och färger

Grafen räknar vanliga `in` och `out` i din nod. Bara utgångar ger grönt, båda ger gult, bara ingångar ger rött och inga ger blått. Ljud och modulation använder samma runda portar. En oscillator med Ratio Mod och en utgång är därför gul. `param` och `nparam` påverkar inte färgen.

## Namn och grupp för nodtypen

Skriv `label "Osc";` bland deklarationerna för att namnge nodtypen i projektet.
Namnet får innehålla mellanslag men inga citattecken eller radbrytningar.
Direktivet är frivilligt och får anges en gång. Kommentarer, lokala namn och
nodens namn påverkar inte vilken typ projektet återanvänder. Portarnas och
parametrarnas namn ingår däremot i typen.

Med `group "Generator";` publicerar du hela nodtypen i gruppen **Generator** i
nodbiblioteket. Projektets noder och sparade nodfiler bidrar till samma
sökbara grupplista. Välj grupp i vänsterkolumnen och rulla där för att se fler.
Gruppen påverkar varken ljudet eller reglagens ordning. Ange högst en grupp
med ett namn som innehåller minst ett synligt tecken.

Öppna Code i Patch och välj Help. Varje kodblock är en komplett nod.

## Kom igång

Öppna Code och sedan Help. Välj ett exempel och klicka på Kopiera.
Välj Tillbaka. Ersätt hela utkastet i den nya noden med exemplet.
Apply kompilerar koden. Cancel avbryter redigeringen.

En nod körs en gång per sample för varje aktiv voice. Deklarera alla namn först.
Skriv sedan beräkningarna i körordning. Varje tilldelning gäller direkt.

~~~rust
in signal;
param gain = 0.5;
out value;
value = signal * gain;
~~~

Koppla en oscillator till signal och value till Output. Gain 0.5 halverar amplituden.
Vill du höra ett exempel utan kablar? Prova Sinuston med hörlursvolymen neddragen.

## Ingångar

Alla ingångar är skrivskyddade float-signaler. Du väljer namnen efter nyckelordet.

`in signal;` ger en signalport utan reglage. Utan kabel får du noll om du inte anger ett standardvärde.
Med `in amplitude = 1;` ger en okopplad port ett. Du kan också skriva `in offset "Offset" = -0.25;`.
När du ansluter en eller flera kablar ersätter kabelsumman standardvärdet, även om summan blir noll.
Kopplar du bort sista kabeln kommer standardvärdet tillbaka.
Mul multiplicerar två signaler. Koppla båda ingångarna för att få ljud.

Röstvariablerna är skrivskyddade och behöver ingen deklaration eller kabel.
Vanliga namn som note är fria. $note är ett heltal.
$frequency ger Hz och $rate ger perioder per sample, alltså $frequency * DT.
`$gate och $trigger` läser hållen status och en puls vid både start och släpp.
`$note` läser notkoden. C-0 = 1, C-4 = 49, A-4 = 58 och B-9 = 120.
`$velocity` läser anslagsstyrkan. I trackern ger hex 40 värdet 0.5 och 00 ger 1.
`audioin l, r;` läser vänster och höger kanal från värden, i den ordningen.
I instrumentvyn är stereoingången tyst. Använd in för ljud från en annan nod.

`param cents = 0;` ger ett reglage utan kabel. Högst 16 rader, varav åtta kan ha kabel.
Skriv en deklaration per ingång. audioin kräver båda namnen.

## Visningsnamn på portar

Skriv ett namn inom dubbla citattecken efter `in` eller `out` för att välja vad som visas på noden. Utan citattecken visas variabelnamnet med samma stora och små bokstäver. Använd variabelnamnet i beräkningarna även när porten har ett visningsnamn.

~~~rust
in signal "Input";
in drivemod "Driver";
out result "Output";
result = signal * (1 + drivemod);
~~~

## Styr modulationsdjupet

Koppla en LFO direkt till en signalingång för full modulation.
För justerbart djup kan du lägga en kodnod mellan LFO:n och ingången.

~~~rust
in signal;
nparam depth "Depth" [-1, 1] = 0.5;
out scaled;
scaled = signal * depth;
~~~

Koppla LFO:n till signal och scaled till den port du vill modulera.
Om LFO:n ger 0,25 skickar noden 0,125 vidare vid Depth 0,5.
Vänd riktningen med negativt djup. Flera kablar till signal summeras före skalningen.

## Modulera OSC och SVF

Osc och LFO använder samma oscillator. Osc börjar i Note och följer noten.
LFO börjar i Hz med 4 Hz och nivå 0,25. Äldre sparade LFO behåller sin tidigare kod.
Ratio visas i Note och Frequency i Hz. Semitones och Cents visas i Note och Sync.
Hz har logaritmisk skala. I Sync ger noll halvtoner och noll cent en period per slag.
Vid 120 BPM ger −12, 0 och +12 halvtoner 1, 2 och 4 Hz. Cents finjusterar.
Sync följer tempot oberoende av not och Ratio. Ratio Mod kan ändra hastigheten.
I Voice har varje röst egen fas och börjar om vid anslag. Start Phase ger en fast
startfas och Offset lägger till en slumpmässig förskjutning. Båda anges i procent av en period.

Välj Sine, Saw, Square, Triangle, Pulse, Noise eller S&H med Wave.
Pulse Width visas för Pulse. Sätt bredden till 50 % och koppla en
LFO till PWM. Höj LFO:ns nivå för att variera pulsbredden kring mittläget.
Noise byter slumpvärde varje sample. S&H håller samma värde till nästa varv.

Koppla en LFO via förstärkningsnoden ovan till Ratio Mod på OSC. Ställ Depth på 0,5.
Om LFO-signalen är 1 höjs tonen då sex halvtoner.
Phase Mod flyttar avläsningen i perioder utan att ändra oscillatorns grundfas.
Ratio visas som en multiplikator. I koden ger `ratio * 16` visat värde.

På SVF ställer du Cutoff Hz och Resonance separat från Freq Mod och Res Mod.
En signal på 0,25 till Freq Mod dubblerar frekvensen.
Resonance börjar på 0.09375, vilket ger Q ungefär 0.707.
En ökning med 0.1875 dubblerar Q upp till gränsen 20.

Äldre patchar med andra portuppsättningar kan behöva byggas om.

## Gemensam DSP före spåren

Lägg en valfri `fn pre_sample()` i fliken DSP. Spelaren anropar funktionen
en gång per stereosample, även i tystnad. Alla använda `accum` har då
nollställts. En `global` behåller sitt värde mellan samples.

```text
global float level;
accum float send;
fn pre_sample() {
    level += (0.25 - level) * 0.001;
    send = level;
}
```

Här närmar sig startvärdet för varje sample gradvis 0,25. Instrumenten
kan läsa `level` med READ och summera bidrag till `send` med ACCUMULATE.
FX läser sedan summan. Anropa inte `pre_sample()` själv.

Äldre låtar med separata Global-patchar eller deklarationerna `globalin`
och `globalout` kan inte öppnas. Bygg om motsvarande funktion i projektkod.

## Voice och Global inom ett spår

Märket G i nodens rubrik betyder spårlokal Global.
En global nod körs en gång per sample före spårets röster, även när de är tysta.
En ny not fortsätter alltså på samma LFO-fas som toner du redan håller.
Två spår som använder samma patch har var sin klocka. Provspelningen har också en egen.

Öppna Shared Pulse (i det tidigare demomaterialet) i Patch. Spela ett ackord en ton
i taget. Den globala triangeln till vänster varierar alla toners pulsbredd i takt.
Byt den till Voice och spela igen för att höra hur varje ton får sin egen rörelse.

Välj Hz eller Sync innan du gör en Osc global. Återgå till Voice för Note.
En global nod kan mata både Voice och Global. En Voice kan bara mata Voice.
Använd `out` för styrsignaler i egen global kod. Not, velocity, gate, trigger,
`aout`, `audioin`, `lastvoice` och `audioout` hör till Voice.

## Återkoppling

I nodbiblioteket under Input har tre noder utgångarna left och right från föregående sample.
Första Stereo In läser den aktuella stereosumman på standardingången.

Last Voice (`lastvoice l,r;`) läser röstens egen utgång, även under release.
Vid nytt anslag börjar den på noll. I FX läser den effektgrafens egen utgång.
Last Track (`lasttrack l,r;`) läser hela spårets summa före FX. I FX är den tyst.
Last FX (`lastfx l,r;`) läser alltid föregående stereosample från den gemensamma FX-utgången.
Alla spår och FX själv får samma retur. Last Track och Last FX fungerar också i spårlokal Global.
Provspelningen har egen röstsumma.

Varje retur begränsas till ±1. Icke-ändliga värden blir noll. Börja med låg nivå,
eftersom samma retur kan förstärkas av flera röster.

## Strängmodell

I String startar en kort bruspuls tonen. Last Voice kostar ett sample.
Medelvärdet av två värden fördröjer ljudet ett halvt sample till.
Fördröjningslinjen använder därför periodlängden minus 1,5 sample.
Sustain styr hur mycket av strängen som återförs. Body styr kroppens bidrag.
En redan klingande sträng kan på så sätt reagera när en annan sträng slås an.

## Typade parametrar

Välj en typ för absoluta värden eller skriv nparam och uparam för
normaliserade värden med 129 nivåer. Alla reglage saknar kabel. Här styr ett läge hur samma
värde visas och används. Utgången ger tiden i sekunder vid 120 BPM.

~~~rust
enum Mode { MS, SYNC };
param Mode mode label "Mode";
uparam duration label "Time" default 50 format "{raw} ms" {
    when mode == Mode.SYNC {
        label "Division" range 1, 16 default 4 format "1/{raw}"
    }
};
out seconds;
seconds = duration * 0.128;
if (mode == Mode.SYNC) { seconds = 2.0 / (duration * 128.0); }
~~~

Enum ger 1–256 namngivna val med heltalsvärden från 0 i angiven
ordning. Två val blir en omkopplare. Fler blir knappar om de ryms,
annars en stegad ratt. Skriv default Mode.SYNC för att börja i Sync.

~~~rust
param i8 transpose label "Transpose" range -48, 48;
param i8 cents range -99, 99 format "{raw} ct";
uparam level default 128 format "{val:.2}";
param f32 attack range 0.001, 2 log default 0.01 format "{val * 1000:.1} ms";
out pitch;
out gain;
pitch = transpose + cents / 100.0;
gain = level;
~~~

* i8, u8, i16 och u16 ger int. Utan range gäller hela typen.
* f32 ger float med förvalt intervall 0…1. log kräver positiva gränser.
* nparam ger −64…64 och delar råvärdet med 64. uparam ger 0…128
  och delar med 128. Smalare range ändrar inte skalan. Råvärdet 32
  ger alltså 0,5 med nparam och 0,25 med uparam.
* label utgår från namnet. default är 0. Ange ett eget startvärde
  i råenheter om intervallet utesluter 0.
* format visar råvärdet med {raw} och DSP-värdet med {val}.
  Multiplicera eller dela med ett tal i fältet. Lägg till exempelvis
  :.2 före slutklammern för två decimaler. Välj mellan 0 och 6.

Använd exempelvis `enum Wave { Sine, Pulse, Hold label "S&H" };` för att visa S&H
och skriva Wave.Hold i koden. Varje when jämför samma enumreglage med ett
eget alternativ. Deklarera enumtypen först. Reglaget kan komma senare.
Med en enda gren kan du skriva `when wave != Wave.Pulse { visible false }`
för att bara visa reglaget för Pulse. Övriga egenskaper ärvs från grunddeklarationen.
En gren kan begränsa range, ändra label, format och default eller
dölja reglaget med visible false. Vid byte behålls giltiga värden.
Övriga får det nya lägets startvärde. Dubbelklick återställer det.

## Presets

Skriv preset bland nodens deklarationer. En kort lista visas som knappar
ovanför rattarna. Vid längre listor kan du klicka på namnet och välja i
listan. Pilarna byter sida när listan är öppen och byter ljud när den är
stängd. Esc stänger listan. Du kan också söka på presetnamn i biblioteket.

~~~rust
enum Mode { Ms, Sync };
param Mode mode;
param u16 time label "Time ms" range 1, 1000 default 250 {
    when mode == Mode.Sync {
        label "Division" range 1, 64 default 8 format "1/{raw}"
    }
};
uparam level default 128;

preset "Quarter second" {}
preset "Soft eighth" {
    mode = Mode.Sync;
    level = 64;
}
preset "Short" { time = 30; }

out seconds;
out gain;
seconds = time / 1000.0;
if mode == Mode.Sync { seconds = 240.0 / (BPM * time); }
gain = level;
~~~

Soft eighth väljer Sync. Time får då standardvärdet 8 för Sync och
Level blir 0,5 i DSP. Skriv råvärden precis som för default och ange
enumvärden med typnamn. Varje parameter får anges högst en gång.
Utelämnade värden återgår till det valda lägets standardvärden, även
för dolda reglage. Ett tomt block återställer hela noden.

Valet gäller den instans du har öppen. Prova att vrida på en ratt.
Custom visas när inget preset matchar. Låten sparar reglagevärdena.
Du kan redigera eller ta bort ett preset utan att ändra ljudet i
tidigare instanser. Vid export används bara de valda värdena.

## Reglage med hakparenteser

```c
param mode "Type" ["LP", "BP", "HP", "NOTCH"];
param semi "Semitones" [-48, 48] = 0;
param samples "Samples" [0, 65535] = 32768;
nparam gain "Gain" [0, 2] = 1;
nparam cents "Cents" [-100, 100] = 0;
```

Dra en ratt uppåt eller nedåt. Håll Shift för finjustering. Dubbelklick återställer
standardvärdet. På en bipolär ratt visar strecket var noll ligger.
Två alternativ ger en omkopplare. När flera knappar ryms kan du klicka direkt
på önskat alternativ. Längre listor får en stegad ratt med aktuellt namn.
En lista ger ett heltalsindex från 0. BP ger 1 och kan läsas med `buf[mode]`.
Heltalsintervall använder i8 för −128…127, annars u8 för 0…255 och u16 upp till 65535.
Exempelvis ger [0, 255] heltalet 255 vid max. Ingen division görs.
Utelämnat startvärde ger noll om möjligt, annars lägsta värdet.

`nparam` visar värdet i din skala. Välj [0, M] eller [-M, M] med M större än noll.
Koden får en float i steg om 1/128. Högsta steget är 127/128.
Gain 1 ovan ger 0.5 i koden. Använd `signal * gain * 2` för rätt förstärkning.
För cent använder du `cents * 100`. Äldre `param` utan intervall ger float.

```c
param attack "Attack" [float 0.001, 2] [display 1000, 0, " ms"] = 0.01;
param sustain "Sustain" [float 0, 1] [display 100, 1, "%"] = 0.7;
param speed "Speed" [float 0.125, 64] [log] [display 1, 3, " Hz"] = 4;
```

Float ger ett kontinuerligt reglage. Sustain kan nå exakt 1. Lägg till [log]
för logaritmisk skala på positiva floatintervall. Display anger faktor, antal
decimaler (0–6) och suffix. Attack visas som 10 ms och DSP får 0.01 sekunder.
Display fungerar även för heltal och nparam i editorns enheter.

`switch` beräknar ett heltalsuttryck en gång. Ange minst ett `case` med unikt heltal.
Endast matchande block körs. Placera ett valfritt `default` sist för värden utan träff.
Du kan nästla `switch`. Här väljer listan hur signalen ska behandlas.
~~~rust
in x; out y; param mode "Mode" ["Direkt", "Invertera", "Tyst"];
switch mode {
    case 0 { y = x; } case 1 { y = -x; }
    default { y = 0; }
}
~~~

## Utgångar

`out value;` skapar en synlig port som du kan dra en kabel från. En nod kan ha flera utgångar.
Kablar följer utgångens namn även när du ändrar deklarationsordningen.

Stereo In delar upp den inkommande stereosignalen på två portar, left och right.
Koppla dem vidare till Audio Output för stereo. Mono Output skickar samma signal
till båda kanalerna. I startgrafen går Stereo In direkt till Audio Output.
`audioout left, right;` skriver direkt till stereomixen utan en separat Output-nod.
`aout active;` anger om rösten ska fortsätta köras. Ett värde skilt från noll är sant.

`out` minns sitt värde. `audioout` och `aout` börjar på noll varje sample.
Flera audioout summeras kanalvis. Inget klipper signalen automatiskt inne i grafen.
Räkna med att flera röster kan låta samtidigt. Lämna utrymme för summan.

~~~rust
in signal;
param balance = 0;
audioout left, right;
left = signal * (1 - balance) * 0.5;
right = signal * (1 + balance) * 0.5;
~~~

Anslut en ljudkälla till signal. Balance går från vänster (-1) till höger (+1).

## Value Track

I spårrubrikens meny kan du växla ett tomt spår mellan Note och Value.
Skriv ett heltal från 000 till 128. Styrpatchen får $value = heltalet / 128.
En tom rad håller senaste värdet. En ny sifferserie ger $trigger under ett sample
även när värdet upprepas. $gate är ett från första värdet, även för 000.
OFF nollställer både värde och gate. Styrpatchen körs före instrumenten.
Använd grafen för att själv forma övergångar mellan värden.

## Track Output och Track Input

Lägg till Track Output i en Value-patch och koppla en signal till den.
Ge utgången ett namn i noddialogen. Flera utgångar kan publicera olika värden.
Lägg till Track Input i ett instrument, en annan styrpatch eller FX och välj
spår och utgång i noddialogen. Alla mottagare får signalen i samma sample.
Kopplingen följer namnbyten och spårinfogning. En saknad källa ger noll.
Kopplingar som skulle skapa en cykel går inte att välja.

## Transport

RPB anger rader per slag, SONGLEN antal sekvenspositioner och PATLEN rader per pattern.
LINELEN är antalet rader i hela låten och SAMPLELEN antalet sample per kanal.
Positionerna börjar på noll. $sample är sampleindex och $time tiden i sekunder.
$songpos anger plats i sekvensen och $pat vilket pattern som spelas där.
$patpos är raden i detta pattern. $line är absolut rad, alltså $songpos * PATLEN + $patpos.
$rowphase går från noll fram till nästa rad, där den börjar om på noll.
$beat räknar slag med bråkdel. $progress går från noll till ett på sista samplet.
Positionerna kan läsas i Voice, Global och FX. Fristående förhandslyssning står på noll.

## Gate och trigger

`$gate och $trigger` ger två signaler med värdena 0 eller 1. Läs dem i samma sample.

`$gate = 1   $trigger = 1`   Första samplet av en ny not. Starta attack eller återställ fas.
`$gate = 1   $trigger = 0`   Noten hålls. Fortsätt spela.
`$gate = 0   $trigger = 1`   Noten släpps. Starta release.
`$gate = 0   $trigger = 0`   Release fortsätter så länge rösten är aktiv.

Trigger rensas när alla noder har körts. Använd `if $gate && $trigger { ... }` för enbart start.
En tom trackercell (0) ändrar inget. OFF (255) släpper den hållna rösten.
En ny not släpper också den gamla rösten, även när tonhöjden är densamma.
Rösten behåller sin not och anslagsstyrka under release. Testa gate för släpp.

Valda aout-bidrag kombineras med logiskt ELLER. Utan sådana bidrag styr gate.
En release behöver alltså ett aktivt bidrag tills ljudet klingat ut. Se Envelope.

## Typer och minne

`float` är 32-bitars flyttal. Signaler, portar och funktionsparametrar är float.
`int` är 32-bitars heltal med tecken. Logik och jämförelser ger int, 0 eller 1.
`1` är int. `1.0` och `1e-3` är float. Blandad aritmetik ger float.
`1 / 2` ger 0. `1.0 / 2` ger 0.5. Heltalsdivision avrundar mot noll.
`int(-2.9)` ger -2. `int(x)` begränsar resultatet till heltalsintervallet och ger 0 för NaN.
Konvertera uttryckligen från float till int. Omvänt går automatiskt.

`float sum = 0;` och `int count;` behåller sina värden mellan samples, precis som `out`.
Ange alltid typen. Utan startvärde börjar både skalärer och arrayer på noll.
Startvärdet sätts när voicen skapas. Skriv `sum = 0;` i koden för nollning varje sample.
Startvärden anges med tal. Beräkna uttryck i en egen sats efter deklarationerna.
~~~rust
in signal;
float z;
out value;
value = z;
z = signal;
~~~

## Uttryck

Operatorer i fallande prioritet. Lika starka binära operatorer räknas från vänster.
`( )` och funktionsanrop
`-  +  !`   tecken och logiskt INTE
`*  /`      multiplikation och division
`+  -`      addition och subtraktion
`<  <=  >  >=` följt av `==  !=` för jämförelser
`&&` följt av `||` för logiskt OCH och ELLER. Noll är falskt.

Tilldela med `=  +=  -=  *=  /=`. Avsluta varje tilldelning med semikolon.
`if x < 0 { y = -x; } else { y = x; }` kör bara vald gren. Else kan utelämnas.

`SR` är samplingsfrekvensen i Hz. `DT` är tiden per sample i sekunder, 1 / SR.
`BPM` är projektets tempo i slag per minut. Utan projekt används 125.
`PI` är pi. `TAU` är två gånger pi, ett helt varv i radianer.
`sin(x)` tar radianer. `exp2(x)` ger två upphöjt till x. Båda ger float.
`floor(x)` avrundar nedåt och `ceil(x)` uppåt. Båda ger float.
`floor(-1.2)` ger -2.0 och `ceil(-1.2)` ger -1.0. `ceil(-0.2)` ger -0.0.
`fract(x)` ger x - floor(x), även för negativa x.

`round(x)` ger närmaste heltal som int. Vid exakt halva väljs det jämna heltalet.
`round(2.5)` ger 2, `round(3.5)` ger 4 och `round(-2.5)` ger -2.
Ett heltal behålls exakt. NaN, oändliga tal och resultat utanför intervallet
för int ger -2147483648. Använd `int(x)` för att avrunda mot noll i stället.

`afract(x)` avrundar fasen till närmaste steg om 2⁻³² och behåller bråkdelen som ett osignerat 32-bitarsvärde. Vid exakt halva steg väljs det jämna heltalet. Resultatet konverteras till float och kan avrundas till 1.0 precis under ett varv. NaN, oändliga tal och värden utanför signerat 32.32 ger 0.

Både `fract` och `afract` ger 0.75 för -1.25. Ett steg på 2⁻³³ ger däremot noll med `afract` och bevaras med `fract`. Behåll `fract` för mycket långsamma förlopp.
`abs(x)`, `min(a,b)` och `max(a,b)` behåller heltal om alla argument är int.

## Heltalsfas

Lagra fasen i en `int`. Ett varv består av 2³² steg. Vid halva varvet
växlar tecknet till negativt och efter ett helt varv är fasen noll igen.

~~~rust
int p;
in pm;
out o;
p = phaseadd(p, 440.0 * DT);
o = phasesin(phaseadd(p, pm));
~~~

`phaseadd(p, delta)` returnerar en ny int. Delta omvandlas till float och
anges i varv med samma avrundning som `afract`. Negativa steg går bakåt.
Ogiltiga steg lämnar fasen oförändrad. Bara tilldelningen till p sparar
den nya fasen, så moduleringen pm påverkar enbart aktuellt sample.

Alla sex funktioner kräver int som första argument. Följande fem ger float.

- `phasefloat(p)` ger fasens översta 24 bitar som ett värde från 0 till strax under 1.
- `phasesin(p)` ger en sinus som börjar vid 0 och stiger.
- `phasesaw(p)` stiger från −1 genom 0 vid halva varvet mot +1.
- `phasesquare(p)` ger +1 under första halvvarvet och −1 under andra.
- `phasetri(p)` stiger från −1 till +1 vid halva varvet och faller sedan tillbaka.

## Funktioner

En lokal funktion tar float-värden och returnerar ett float-uttryck.
Definiera den före användning. Skicka in nodens signaler som argument.
Funktionen får läsa globala konstanter och anropa inbyggda eller tidigare funktioner.
Den har inget eget beständigt minne och kan inte anropa sig själv.

~~~rust
fn limit(x) { return min(1, max(-1, x)); }
in signal;
param drive = 2;
out value;
value = limit(signal * drive);
~~~

Med drive 2 blir en insignal på 0.3 till 0.6. En insignal på 0.8 begränsas till 1.
`random()` ger ett signerat värde från −1 till 1. För brus kan du använda värdet direkt. För ett värde från 0 till 1, använd `0.5 + 0.5 * random()`. Alla noder och röster i spelaren delar samma slumpföljd.
Anropa standardgeneratorn i nodens kod eller i en projektfunktion. På fliken DSP kan du dela variabler, skriva egna funktioner och ersätta random() för hela låten.

Deklarera `accum float send;` i Project Code för en summa som börjar på noll varje sample.
Välj send i ACCUMULATE för att addera en signal och i READ för att läsa summan.
Använd `global float send;` i stället om summan ska finnas kvar mellan samples.

## Arrayer och for

Arrayer har fast positiv längd och minns sina värden. Alla element får samma startvärde.
Index är int från 0 till längden minus ett. Ett felaktigt direkt index ger kompileringsfel.
Ett ogiltigt dynamiskt index läser noll och skriver ingenting.
~~~rust
in signal;
out value;
float buf[4]; int pos;
float sum;
sum = 0;
buf[pos] = signal;
pos += 1;
if pos == 4 { pos = 0; }
for i in 0..4 { sum += buf[i]; }
value = sum / 4;
~~~
Här medelvärdesbildas fyra samples. Räknaren i är skrivskyddad och går från 0 till 3.
Intervallet börjar på 0 och slutar före ett fast heltal. Noll varv är tillåtet.

## Sinuston

En komplett oscillator som går direkt till stereo. Spela en not för att höra den.
A-4 har kod 58. Tolv halvtoner upp fördubblar frekvensen. DT ger fassteg per sample.
~~~rust
param ratio = 1; in phasemod;
param semitones; param cents; param offset;
float phase; float hz;
audioout left, right;
hz = $frequency * ratio * exp2((semitones + cents / 100) / 12);
if $trigger && $gate { phase = offset * random(); }
phase = fract(phase + hz * DT);
left = sin(TAU * (phase + phasemod)) * $velocity * $gate * 0.1;
right = left;
~~~
Utan envelope kan starten och slutet klicka. För mjuka kanter, se Envelope.

## Envelope

ADSR som i fabriksnoden. A, D och R anges i sekunder. Sustain är nivån 0-1 efter decay.
~~~rust
param attack = 0.01; param decay = 0.1; param sustain = 0.7; param release = 0.25;
out value;
fn samples(t) { return min(2147483647, max(1, floor(t * SR + 0.5))); }
aout active;
float level; float start; int n; int falling; int len;
if $trigger { n = 0; start = level; falling = 0; }
if n < 2147483647 { n += 1; }
if $gate {
    if !falling {
        len = int(samples(attack)); level = min(1, n / float(len));
        if n >= len { falling = 1; n = 0; }
    } else { level = 1 - (1 - min(1, max(0, sustain))) * min(1, n / samples(decay)); }
} else { len = int(samples(release)); level = start * (max(0, len - n) / float(len)); }
value = level * $velocity; active = $gate || level > 0;
~~~

## Stereoeffekt

Öppna FX. Där finns en gemensam graf för hela låten. Standardingången Stereo In tar emot
alla nya spår. Lägg till Mono In eller Stereo In för att behandla grupper av spår separat.
Namnge ingången i noddialogen. Öppna spårrubrikens meny i Tracker och välj ingång.
Två spår med samma instrument kan välja olika ingångar. Om en extra ingång tas bort
går dess spår tillbaka till standardingången.

Tar du bort den första Stereo In behåller spåren sina destinationer. Spår som
går till standardingången hörs via den noden igen när du lägger till en ny
Stereo In och kopplar den till Audio Output. Övriga ingångar påverkas inte.

Varje spår summerar först sina röster. En monoingång får medelvärdet av vänster och höger.
På en stereoingång behålls kanalerna. Mono Output från ett instrument ger samma signal
i båda kanalerna. Flera spår till samma ingång summeras i spårordning.

För att byta plats på vänster och höger på standardingången kan du ersätta
startkedjan med denna kodnod. Negativa värden på level vänder polariteten.

~~~rust
audioin l, r;
param level = 1;
audioout left, right;
left = r * level;
right = l * level;
~~~

Välj FX igen och spela låten. I instrumentvyn är stereoingången tyst.
FX körs även vid tyst ingång och när aout är noll.
Gate är på, trigger är av, note är 0 och velocity är 1.
Använd OPEN PATCH för att byta FX-graf.

## Ljudkällor

Sök i nodbiblioteket efter White Noise, Pink Noise eller Brown Noise. Vitt brus har
mest diskant av de tre. Prova Pink Noise med Decay på 80 ms för en virvel.
Koppla brus och Decay till varsin ingång på Mul och skicka resultatet till Mono Output.

FM Operator är en sinusoscillator. Koppla en annan FM Operator till fm.
Ställ den första på Ratio 2 och öka Index på den andra för fler övertoner.
Index anger fasförskjutning i varv vid insignal 1.

Supersaw blandar tre sågtänder. Spread styr hur många cent de yttre rösterna
ligger under och över mitttonen.

Karplus-Strong efterliknar en knäppt sträng. Feedback styr hur länge den klingar.
Varje röst har en egen buffert på 4096 sample. Vid 48 kHz ryms toner från cirka 12 Hz.
Använd Mul och en envelope för att styra volym och röstlängd.

## Modulation

AD stiger till full nivå och klingar av. Decay startar direkt på full nivå.
Båda spelar klart efter att du släppt tangenten. Tiderna anges i millisekunder.

Pitch Envelope ger en tonhöjdsändring i oktaver. Koppla den till Ratio Mod på Osc.
Prova Amount 24 och en förstärkningsnod med Depth 0,5 för att börja en oktav över noten.
Sätt Decay till 40 ms för en snabb tonhöjdssvepning på en baskagge.

Sample & Hold läser x när clock går från noll eller negativt till positivt.
Koppla White Noise till x och en fyrkants-LFO till clock för slumpvisa steg.
Skicka resultatet till Slew för mjukare övergångar. Time anger hur lång tid
det tar att ändra nivån med en enhet.

## Signalverktyg

Constant ger ett fast värde. Mixer summerar upp till fyra signaler med egna nivåer.
Sänk nivåerna om summan blir för stark. Crossfade går från a till b med Mix.
Pan fördelar en monosignal mellan left och right. I mitten får varje sida halva nivån.
Stereo Width tar l och r. Width 0 ger mono, 100 originalet och 200 dubbel sidonivå.

Clamp begränsar signalen mellan två nivåer. Abs gör negativa värden positiva.
Invert byter tecken. Min och Max väljer det lägre respektive högre av två värden.

Note ger notnummer (58 vid 440 Hz). Velocity ger anslagsstyrka.
Gate ger 1 medan tonen hålls och 0 när den släpps. Utgången pulse ger trigger.

## Distortion

Sök i nodbiblioteket efter Distortion, Wavefolder eller Saturator.
Koppla l till vänster insignal och använd left för mono. För stereo använder du
även r och right. I FX kopplar du effekten mellan Stereo In och Audio Output.

Öka Drive för mer distorsion. Mix väljer andelen bearbetad signal.
Distortion har fem lägen. Hard Clip kapar topparna. Soft Clip rundar av dem.
Asymmetric behandlar negativa värden mildare. Foldback viker tillbaka topparna.
Rectify gör signalen positiv. Level styr nivån före blandning med originalet.

Wavefolder har Bias som flyttar signalen före vikning. Saturator har Warmth
som blandar mellan två mjuka kurvor. Prova en långsam LFO till Drive Mod
och höj LFO:ns nivå från noll.

Sätt DC Blocker efter Rectify eller Asymmetric för att ta bort likspänning.
Börja med Cutoff på 20 Hz. Högre värden dämpar mer bas.

## Digitala effekter

Bit Reducer sänker bitdjupet. Prova Bits 4 på trummor för tydliga trappsteg.
Decimator håller kvar båda kanalernas värden mellan samplingarna. Vid 48 kHz
och Rate Hz 12000 tar den ett nytt stereopar vart fjärde sample.

Koppla l till vänster insignal och r till höger. Ta ut ljudet på left och right.
Mix 0 ger originalljudet och Mix 100 ger enbart effekten.
Koppla en LFO via förstärkningsnoden till Bits Mod eller Rate Mod.
Med Bits 8 och Depth 0,5 ger en signal på +1 ett bitdjup på 12.

## Stereo och filter

I FX kopplar du Stereo In till l och r och skickar left och right
till Audio Output. Mix 0 ger originalet, Mix 100 enbart effekten.

Comb Filter ger en serie täta ekon. Med Time 10 ms och positiv Feedback
förstärks frekvenser med 100 Hz mellanrum. Börja med låg återkoppling.
Vid höga samplingsfrekvenser begränsar bufferten tiden till 8192 sample.

EQ delar upp ljudet vid 250 och 4000 Hz. Low, Mid och High anges i dB.
Med alla tre på noll går ljudet igenom oförändrat.

## Dynamik

Compressor och Limiter styr båda kanalerna efter den starkaste signalen.
Threshold och Ceiling anges i procent av full nivå.

Compressor dämpar nivåer över Threshold. Ratio 4 släpper igenom en fjärdedel
av den överskjutande amplituden när förstärkningen har stabiliserats.
Attack och Release anger hur många ms det tar att halvera avståndet till
önskad förstärkning. Prova Mix 50 för att blanda in originalet.

Limiter sänker förstärkningen direkt och återgår gradvis med Release.
Prova den sist på Master med Ceiling 95. Taket gäller enskilda sample.

## Delay

Lägg till Delay i FX. Bryt direktkopplingen och koppla Stereo In till l och r.
Koppla left och right vidare till Audio Output. Börja med låg lyssningsnivå.
Välj Echo, Chorus, Flanger eller Reverb ovanför rattarna. De använder följande startvärden
med Mode Ms och Dry 1. Siffrorna använder decimalpunkt som i editorn.

| Effekt | Time ms | Count | Pre Gain | Feedback | Damp | Rate | Depth |
|---|---:|---:|---:|---:|---:|---:|---:|
| Eko | 250 | 1 | 0.5 | 0.625 | 0.375 | 0 | 0 |
| Chorus | 20 | 1 | 0.65 | 0.1 | 0.2 | 0.32 | 0.6 |
| Flanger | 3 | 1 | 0.6 | -0.65 | 0.1 | 0.25 | 0.45 |
| Reverb | 250 | 8 | 0.25 | 0.85 | 0.4 | 0.1 | 0.15 |

Mode bestämmer hur tidsratten fungerar.

* **Ms** visar Time i millisekunder.
* **Sync** visar Division från 1/1 till 1/64. En helnot är fyra slag.
  Vid 120 BPM blir 1/8 ett kvarts sekund och 1/12 en åttondelstriol.
  Låtens tempo och samplingsfrekvens bestämmer antalet sample direkt.
* **Note** följer den spelade tonens period. Key 58 (A4) ger samma ton,
  70 ger en oktav högre och halverar tiden. Utan spelad ton väljer Key
  tonhöjden direkt, till exempel 440 Hz vid 58 i en Global-nod.

När du byter läge behålls giltiga värden. Dubbelklick på tidsratten
återställer 250 ms, 1/8 respektive Key 58.

Vid Count 1 styr den valda tiden ekots längd. Vid 48 kHz ryms en sekund per kanal,
vid 96 kHz en halv sekund. Med flera linjer styr Time rummets storlek.
Vid 250 ms får du ungefär 25–37 ms i åtta parallella linjer per kanal.
Höger kanal har något längre tider. Varje linje rymmer då 6000 sample.

Pre Gain styr hur mycket som går in i varje linje. Halva värdet ger en
fjärdedel av signalen. Linjerna summeras, så sänk Pre Gain när Count ökar.
Dry styr direktljudet. Ett DC-filter verkar på hela summan.
Negativ Feedback vänder tecknet på varje upprepning. Damp dämpar diskanten.

Rate styr hastigheten på svepet och Depth hur långt fram i bufferten noden
läser. Båda har en fjärdepotenskurva. Sätt Depth till noll för ett fast eko.
De fem Mod-ingångarna adderar en signal till Pre Gain, Feedback, Damp, Rate och Depth.
Stora ändringar av tid eller Count kan ge klick eller återge äldre ekon.

### Förberäknade tider vid export

Vid låtexport kan fasta tider i Ms och Sync lagras som antal sample i
en gemensam u16-tabell. Identiska följder av längder inom samma nodtyp
delar plats. Vid 48 kHz ger exempelvis 250 ms och 1/8 vid 120 BPM samma
tabellvärde, 12000. En sekund ger 48000. Spelaren läser orden direkt
utan att normalisera dem. Note beräknas under uppspelning.

Även egna noder kan använda optimeringen automatiskt. Exportern undersöker
en ensam loop på toppnivå med högst 64 varv. Den kan ersätta en beräkning
av ett lokalt heltal med en tabelläsning när den känner till värdet för
varje aktivt varv i varje instans. Den prioriterar beräkningar med flera
operationer. Negativa värden, värden över 65535 eller beroenden på exempelvis
en ljudsignal gör att beräkningen får vara kvar. Projektets egna tabeller
har företräde inom gränsen på 1024 ord.

## Felsökning

Kompilatorn räknar rader och kolumner från 1. Börja med det första felet.
Kontrollera även raden före markeringen. Där kan ett semikolon saknas.
Deklarera varje namn en gång, före alla beräkningar. `//` inleder en radkommentar.
Använd A-Z, a-z, siffror och understreck. Börja aldrig med en siffra.
Stora och små bokstäver skiljer sig. Nyckelord och konstanter är låsta. Funktionerna i Standard Library kan ersättas med egna fn-definitioner.

Tyst nod? Kontrollera att out är kopplad till något som når Output eller använd audioout.
Kontrollera gate, velocity och reglagens värden. Kontrollera att signalportarna har kablar.
Om en release klipps av, kontrollera att aout förblir sann medan nivån är positiv.
Om tonen aldrig tar slut, kontrollera att nivån faktiskt når noll.

Koppla loss portar och ta bort exponerade reglage innan du tar bort deras namn.
Reglage med samma namn behåller sina tidigare värden när du kompilerar om.
Källtexten får vara högst 64 KiB i UTF-8. Stora arrayer och loopar kan överskrida budgeten.
Vid fel fortsätter föregående patch spela. Rätta utkastet och försök igen med Apply.
