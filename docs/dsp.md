# DSP Code

Öppna Code i Patch och tryck F1. Varje kodblock är en komplett nod.

## Kom igång

I Patch, välj Code. Öppna hjälpen med F1. Välj ett exempel och klicka på Kopiera.
Gå tillbaka med Esc. I en ny nod ersätter Ctrl+A följt av Ctrl+V hela utkastet.
Ctrl+Enter kompilerar. Esc i själva editorn avbryter. Ctrl+Z ångrar en ändring.

En nod körs en gång per sample för varje aktiv voice. Deklarera alla namn först.
Skriv sedan beräkningarna i körordning. Varje tilldelning gäller direkt.

~~~rust
in signal;
in gain = 0.5;
out value;
value = signal * gain;
~~~

Koppla en oscillator till signal och value till Output. Gain 0.5 halverar amplituden.
Vill du höra ett exempel utan kablar? Prova Sinuston med hörlursvolymen neddragen.

## Ingångar

Alla ingångar är skrivskyddade float-signaler. Du väljer namnen efter nyckelordet.

`in cutoff = 0.5;` ger en synlig ingång. Utan kabel används reglaget.
Startvärdet är ett tal med valfritt tecken. Utan startvärde blir det noll.
En kabel ersätter reglagets värde med signalen från en annan nod.

Följande ingångar hämtas från aktuell voice och behöver inga kablar.
`gtin gate, trigger;` läser hållen status och en puls vid både start och släpp.
`nin note;` läser notkoden. C-0 = 1, C-4 = 49, A-4 = 58 och B-9 = 120.
`vin velocity;` läser anslagsstyrkan. I trackern ger hex 40 värdet 0.5 och 00 ger 1.
`audioin l, r;` läser vänster och höger kanal från värden, i den ordningen.
I instrumentvyn är stereoingången tyst. Använd in för ljud från en annan nod.

En Code-nod har plats för sex synliga in. Övriga ingångar räknas separat.
Skriv en deklaration per ingång. Paren gtin och audioin kräver båda namnen.

## Utgångar

`out value;` skapar en synlig port som du kan dra en kabel från. Högst en per Code.
`audioout left, right;` skriver direkt till stereomixen utan en separat Output-nod.
`aout active;` anger om rösten ska fortsätta köras. Ett värde skilt från noll är sant.

Utgångar börjar på noll varje sample. Tilldela båda kanalerna för centrerat ljud.
Flera audioout summeras kanalvis. Inget klipper signalen automatiskt inne i grafen.
Räkna med att flera röster kan låta samtidigt. Lämna utrymme för summan.

~~~rust
in signal;
in balance = 0;
audioout left, right;
left = signal * (1 - balance) * 0.5;
right = signal * (1 + balance) * 0.5;
~~~

Anslut en ljudkälla till signal. Balance går från vänster (-1) till höger (+1).

## Gate och trigger

`gtin g, t;` ger två signaler med värdena 0 eller 1. Läs dem i samma sample.

`g = 1   t = 1`   Första samplet av en ny not. Starta attack eller återställ fas.
`g = 1   t = 0`   Noten hålls. Fortsätt spela.
`g = 0   t = 1`   Noten släpps. Starta release.
`g = 0   t = 0`   Release fortsätter så länge rösten är aktiv.

Trigger rensas när alla noder har körts. Använd `if g && t { ... }` för enbart start.
En tom trackercell (0) ändrar inget. OFF (121) släpper den hållna rösten.
En ny not släpper också den gamla rösten, även när tonhöjden är densamma.
Rösten behåller sin not och anslagsstyrka under release. Testa gate för släpp.

Valda aout-bidrag kombineras med logiskt ELLER. Utan sådana bidrag styr gate.
En release behöver alltså ett aktivt bidrag tills ljudet klingat ut. Se Envelope.

## Typer och minne

`float` är 32-bitars flyttal. Signaler, portar och funktionsparametrar är float.
`int` är 32-bitars heltal med tecken. Logik och jämförelser ger int, 0 eller 1.
`1` är int. `1.0` och `1e-3` är float. Blandad aritmetik ger float.
`1 / 2` ger 0. `1.0 / 2` ger 0.5. Heltalsdivision avrundar mot noll.
`int(-2.9)` ger -2. Konvertera uttryckligen från float till int. Omvänt går automatiskt.

`float sum = 0;` och `int count;` är lokala och börjar om varje sample.
`state z;` är samma som `state float z = 0;` och minns sitt värde mellan samples.
`state int pos = 0;` är en beständig heltalsräknare. Varje voice har eget minne.
Startvärden anges med tal. Beräkna uttryck i en egen sats efter deklarationerna.
~~~rust
in signal;
state z;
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
`PI` är pi. `TAU` är två gånger pi, ett helt varv i radianer.
`sin(x)` tar radianer. `exp2(x)` ger två upphöjt till x. Båda ger float.
`floor(x)` avrundar nedåt. `fract(x)` ger x - floor(x), även för negativa x.
`abs(x)`, `min(a,b)` och `max(a,b)` behåller heltal om alla argument är int.

## Funktioner

En egen funktion tar float-värden och returnerar ett float-uttryck.
Definiera den före användning. Skicka in nodens signaler som argument.
Funktionen får läsa globala konstanter och anropa inbyggda eller tidigare funktioner.
Den har inget eget state och kan inte anropa sig själv.

~~~rust
fn limit(x) { return min(1, max(-1, x)); }
in signal;
in drive = 2;
out value;
value = limit(signal * drive);
~~~

Med drive 2 blir en insignal på 0.3 till 0.6. En insignal på 0.8 begränsas till 1.
Sänk nivån efter noden när du jämför med originalet.

## Arrayer och for

Lokala variabler och state kan ha fast positiv längd. Alla element får samma startvärde.
Index är int från 0 till längden minus ett. Ett felaktigt direkt index ger kompileringsfel.
Ett ogiltigt dynamiskt index läser noll och skriver ingenting.
~~~rust
in signal;
out value;
state float buf[4];
state int pos;
float sum;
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
nin note;
vin velocity;
gtin gate, trigger;
in pitch = 0;
state phase;
float hz;
audioout left, right;
hz = 440 * exp2((note + pitch - 58) / 12);
if trigger && gate { phase = 0; }
phase = fract(phase + hz * DT);
left = sin(TAU * phase) * velocity * gate * 0.1;
right = left;
~~~
Utan envelope kan starten och slutet klicka. För mjuka kanter, se Envelope.

## Envelope

Fabriksnodens AR-kod med reglagens startvärden. Attack och release anges i sekunder.
~~~rust
in attack = 0.01;
in release = 0.25;
out value;
gtin gate, trigger;
vin velocity;
state level;
aout active;
if gate && trigger { level = 0; }
if gate { level = min(1, level + DT / max(DT, attack)); }
else { level = max(0, level - DT / max(DT, release)); }
value = level * velocity;
active = gate || level > 0;
~~~
Koppla value till Gain-nodens gain och en oscillator till signal. Koppla Gain till Output.
Nivån ändras linjärt. Släpper du vid halva nivån tar release halva den angivna tiden.

## Felsökning

Kompilatorn räknar rader och kolumner från 1. Börja med det första felet.
Kontrollera även raden före markeringen. Där kan ett semikolon saknas.
Deklarera varje namn en gång, före alla beräkningar. `//` inleder en radkommentar.
Använd A-Z, a-z, siffror och understreck. Börja aldrig med en siffra.
Stora och små bokstäver skiljer sig. Nyckelord, inbyggda funktioner och konstanter är låsta.

Tyst nod? Kontrollera att out är kopplad till något som når Output eller använd audioout.
Kontrollera gate, velocity och reglagens värden. En inkopplad kabel ersätter reglaget.
Om en release klipps av, kontrollera att aout förblir sann medan nivån är positiv.
Om tonen aldrig tar slut, kontrollera att nivån faktiskt når noll.

Koppla loss portar och ta bort exponerade reglage innan du tar bort deras namn.
Reglage med samma namn behåller sina tidigare värden när du kompilerar om.
Källtexten får vara högst 64 KiB i UTF-8. Stora arrayer och loopar kan överskrida budgeten.
Vid fel fortsätter föregående patch spela. Rätta utkastet och försök igen med Ctrl+Enter.
