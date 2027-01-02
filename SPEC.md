# Synthen

Designspecifikation · utkast 0.4

Synthen är en trackerbaserad DAW med en visuell modulär synth. Målet är att kunna bygga ett instrument med några få färdiga moduler, spela det direkt och vid behov öppna varje modul ända ner till DSP-koden. Första exportmålet är musik och spelare för ett 4K-intro. Hela introt delar på 4096 byte, så det är storleken efter packning tillsammans med resten av introt som räknas.

Dokumentet beskriver avsedd funktion. **Förslag** är arbetsval som får ändras efter prototyper och mätningar. **Öppet** markerar beslut som återstår. Kodexempel visar tänkt syntax.

## 1. Projekt och delning

Ett projekt innehåller en patchpool, patterns, ett arrangemang och två slags sektioner. Varje sektion refererar till en patch och har en egen routing. Flera sektioner kan använda samma patch.

| Egenskap | Track | Effect lane |
|---|---|---|
| Styrning | En kolumn i arrangemanget | Körs kontinuerligt |
| Voices | Egen uppsättning per track | En permanent voice |
| Insignal | Not, velocity, gate och trigger | Summerat vänster- och högerljud |
| Utgång | En vald lane | En vald lane, eller fysisk utgång för lane 0 |

Patchen beskriver beräkningen. Varje voice har eget minne för exempelvis fas, envelope och delay. Om två tracks använder samma patch ska varken noter, DSP-tillstånd eller val av standarddestination läcka mellan dem. En ändring i den delade patchen gäller båda.

Samma grafeditor, DSP-språk och exekveringsmodell används för instrument och effekter. Projektfilen bevarar redigerbar grafik, moduldefinitioner, referenser och parametrar. Exportens opcode-nummer, interna lane-ordning och packning hör enbart till kompilatorn.

### Projektfiler

Projektfilen är versionsmärkt JSON i UTF-8. Version 1 lagrar projektets tidsinställningar, patchpool, tracks, lanes, patterns med celler och sekvensen. Poolreferenser bevaras även när flera positioner använder samma pattern. Första versionen lagrar patchnamn. Låtfiler innehåller även patcharnas nodgrafer.

Öppning ska avvisa okända formatversioner, ogiltiga tidsinställningar, felaktiga kolumn- och radantal, ogiltiga lagrade celler, saknad master och brutna referenser. Ingen del av ett felaktigt projekt ska ersätta det öppna projektet. Vid sparning ska hela filen skrivas färdigt innan den ersätter en befintlig fil.

## 2. Tracker

### Projektvyn

Trackern är huvudarbetsytan. Layout och arbetsflöde ska ligga nära Renoise. Användaren ska kunna redigera noter och justera det valda instrumentet utan att lämna arrangemanget.

| Placering | Innehåll |
|---|---|
| Överst | Projektmeny, transport, inspelning och BPM |
| Vänster | Sekvens med patternreferenser och namngivna, fällbara sektioner |
| Mitten | Patterneditor med radnummer och en kolumn för not och velocity per track |
| Höger | Projektets patchpool med sökning och val av patch |
| Nederst | Flikar för valt tracks patch och FX-routing. Automation är en möjlig senare flik. |
| Statusrad | CPU-belastning, aktiva voices, patchstorlek och uppskattad exportstorlek |

Varje track har eget namn och egen färg som följer med mellan patterneditor och routingvy. Trackhuvudet kan fällas ihop till en smal kolumn. Två tracks som delar patch kan ha helt olika namn och färger.

Varje pattern har ID, namn och färg. Sekvensen visar vilka patterns som återanvänds och hur många gånger. Att duplicera en sekvensposition återanvänder referensen. *Make unique* ger den valda positionen en egen kopia av patternet. Ändringar i ett delat pattern syns på alla positioner som fortfarande refererar till det.

När användaren väljer ett track visar patchfliken dess nodgraf. Visa tydligt om patchen delas av flera tracks eftersom ändrade patchparametrar påverkar dem alla. Varje track har en egen destination.

Namn, färger, sektionsrubriker och annan visuell metadata sparas i projektet och utelämnas vid introexport.

### Lägg till och ta bort tracks

Nya projekt börjar med ett track. Ctrl+T lägger till ett tomt track efter markerat track med eget namn och färg samt samma patch och FX-destination. Markera det nya tracket. Ctrl+Shift+T tar bort markerat track och väljer närmaste kvarvarande track, i första hand nästa. Behåll minst ett track. Högerklick på ett trackhuvud visar samma kommandon. Bekräfta borttagning om någon pattern i projektet har en not eller OFF på tracket. Avbryt utan att ändra projektet. Infoga eller ta bort motsvarande kolumn en gång i varje pattern, även delade och oanvända. Bevara övriga noter, velocity, namn, färger, routing, patchpool och sekvens vid ändring och när låten sparas och läses in. Stoppa pågående låt vid genomförd strukturändring. Kortkommandona ska inte spela noter eller störa textredigering. Varje track i patterneditorn är 160 logiska pixlar brett även när det finns extra utrymme. Lämna ytan till höger om sista synliga tracket tom och utan träffytor för rader och rubriker. Horisontell navigering ska visa valt track även när alla tracks inte ryms. Alla tracks ska vara åtkomliga även i routingvyn.

### Namn och färger i trackern

Dubbelklick på en spårrubrik eller en patternrad i sekvensen öppnar namn och färg för just det spåret eller patternet. Om sekvenslistan flyttas efter första klicket ska dubbelklicket fortfarande avse första träffen. Ett enkelt klick behåller sin vanliga funktion. Visa befintligt namn och färg, en palett och antal positioner som delar ett pattern.

Skriv för att ersätta det markerade namnet. Det går också att bara byta färg. Enter eller Apply sparar båda ändringarna tillsammans. Esc eller Cancel lämnar båda oförändrade. Tomma namn accepteras inte. Medan dialogen är öppen går inmatningen till dialogen. Inga noter skrivs eller startas av textinmatning. Pågående uppspelning fortsätter.

Delade patternreferenser visar samma namn och färg. Unique kopierar den egna etiketten och efterföljande ändringar stannar på kopian. Spårets etikett påverkar varken patchen eller andra spår. Save Song och Open Song bevarar etiketterna.

### Patchborttagning

Vid stopp öppnar X på en patchrad en bekräftelse utan att tilldela patchen. Enter bekräftar borttagningen och Esc avbryter. Visa antal referenser. Behåll minst en patch. Tracks som använde den borttagna patchen får första kvarvarande patchen och berörda FX-lanes får genomgång. Övriga referenser och grafer ska fortfarande stämma efter sparning och återläsning.

### Projekt och tid

Ett projektpattern innehåller alla tracks sida vid sida. Arrangemanget är en sekvens av sådana patterns. Varje cell lagrar alltid not och velocity. Patchvalet hör till tracket.

BPM och rader per slag styr tiden. Rader per slag är en tvåpotens. Tempot är konstant. Gemensam patternlängd väljs som en tvåpotens per projekt och påverkar bara indelningen. Ingen ytterligare timingparameter behövs. Beräkna radgränser från absolut radnummer för att undvika avrundningsdrift.

`sample(rad) = floor(rad × SR × 60 / (BPM × rader_per_slag))`

### Tidsinställningar i trackern

Vid stopp kan användaren ändra Rows per beat (RPB) mellan 1, 2, 4, 8, 16 och 32 samt gemensam patternlängd (Rows) mellan 1, 2, 4, 8, 16, 32, 64, 128 och 256 rader. Standard är 4 och 64. Visa båda värdena i trackern. Befintliga låtar med 4 och 64 ska fortfarande fungera. Spara och läs inställningarna med låten.

RPB ändrar tidsavstånd mellan rader, markeringar för slag och sidsteg utan att flytta celler. Längdändring behåller radindex, pattern-ID, delning, namn, sektioner och sekvensordning. Förlängning lägger till tomma rader. Om förkortning skulle radera noter eller OFF i något pattern, även oanvända, ska användaren först se en varning med antalet berörda celler och aktivt bekräfta borttagningen. Avbrott lämnar projektet orört. Efter förkortning begränsas markören och line jump till sista radens index. Line jump har även kvar övre gränsen 63.

Hela sekvensen och dess loopar följer absoluta radgränser enligt Projekt och tid. Vid patternbyten behålls voice-tillstånd. Editorns spelrad, liveändringar och navigering använder de aktuella inställningarna. Ingen ändring av RPB eller längd får ske under pågående uppspelning.

### Noter och velocity

En trackerrad innehåller en notkolumn och en velocitykolumn. En tom rad lämnar föregående gate oförändrad. En hållen not fortsätter över patternbyten även om hela nästa trackkolumn är tom. Bara explicit OFF eller en ny not släpper den hållna noten. En ny not startar en ny voice även vid samma tonhöjd.

| Händelse | Föreslagen notkod | Lagrad velocity | Betydelse |
|---|---:|---:|---|
| Tom | 0 | 0 | Ingen händelse |
| C-0 … B-9 | 1–120 | 0 | Note-on med velocity 128 |
| C-0 … B-9 | 1–120 | 1–127 | Note-on med angivet värde |
| OFF | 255 | 0 | Note-off |
| Reserverat | 122–127 | — | Ej definierat |

När användaren matar in 128 lagrar editorn 0. En inmatad nolla på en not betyder också full styrka. OFF har alltid velocity 0. Avkoda därför nottypen före velocity. Notkod och velocity ryms i sju bitar vardera. Exakt bitpackning bestäms vid export.

### Velocity i patterneditorn

Varje track har tre markörpositioner i ordning från vänster till höger. De är not, hög hexsiffra och låg hexsiffra. Velocity visas på noter med två hexsiffror. Tomma rader och OFF visar `..` i velocitykolumnen.

**På en not visas full styrka som `80` och lagras som `00`.** Inmatning av `80` normaliseras direkt till `00` i lagringen. Vid note-on avkodar spelaren `00` till `0x80` (128 decimalt), vilket ger `vin = 1.0`. OFF och tomma rader utlöser aldrig denna omvandling.

I edit mode har `0–9` och `A–F` företräde framför pianot i velocitykolumnen. Ersätt bara markerad nibble i det lagrade värdet och behåll den andra. En låg siffra `C` på full styrka ger därför fortfarande `0C`. Kontrollera det sammansatta värdet före lagring. Värden över `0x80` ignoreras utan att flytta markören. Efter varje godkänd siffra sker line jump direkt i samma nibble. Exempelvis ger hög siffra `4` på `2F` resultatet `4F` och markören stannar i den höga kolumnen på nästa målrad.

### Tangentbord, MIDI och fokus

Det virtuella pianot använder svensk fysisk tangentbordslayout. Nedre raden börjar på C i vald oktav och övre på C en oktav högre. Komma och Q spelar samma ton.

~~~text
Z S X D C V G B H N J M , L . Ö -
Q 2 W 3 E R 5 T 6 Y 7 U I 9 O 0 P Å ` ¨
~~~

Stöd även externt MIDI-keyboard med inkommande velocity. Tangent ned och upp ger note-on respektive note-off. Ignorera automatisk tangentrepetition. Följ varje nedtryckt tangent till dess ursprungliga not och instrument även efter oktavbyte, trackbyte eller start av textredigering. Släpp virtuella tangenter om applikationen förlorar fokus.

Markering och musinteraktion med rattar, knappar, kablar och routing ska bevara tangentbordets spel- och redigeringskontext. Explicit textredigering, till exempel dubbelklick på en namnetikett, tar tillfälligt över inmatningen.

### Navigering och edit mode

| Tangent i trackern | Funktion |
|---|---|
| Numpad / och * | Sänk respektive höj basoktaven |
| Numpad − och + | Minska respektive öka line jump |
| Page Up / Page Down | Flytta 4 × rader per slag bakåt respektive framåt |
| Upp / ned | Flytta en rad |
| Vänster / höger | Flytta en markörposition |
| Tab / Shift+Tab | Gå till nästa respektive föregående spår i patterneditorn. Behåll rad och position (not, hög eller låg velocitysiffra). Gå runt mellan sista och första spåret. |
| Esc | Växla edit mode |

Page Up och Page Down stannar vid första respektive sista raden i aktuellt pattern, även vid upprepade tryck. De byter aldrig pattern och går aldrig runt. Upp- och nedpil samt line jump räknas modulo aktuellt patterns radantal. I edit mode flyttar not, OFF och varje godkänd velocitysiffra markören det valda antalet rader. Steg 0 håller kvar raden. Utanför edit mode kan användaren provspela utan att skriva eller flytta markören. Visa oktav, line jump och edit mode i transportfältet.

### Första spelbara trackervyn

F2 växlar mellan Tracker och instrumenteditorn. Tangenttryck runt ett vybyte behandlas i inmatningsordning även inom samma bildruta. Tracker börjar med ett 64-raders pattern, ett track med den befintliga startpatchen. Varje track har en egen pool med 16 voices. Provspelning använder en separat pool. BPM börjar på 125, med fyra rader per slag.

Mellanslag startar från rad 0 eller stoppar. Uppspelningen loopar med absoluta radgränser även över varv. Tomma rader vid omstart behåller gaten. Spelraden markeras separat från editmarkören. Ändringar av celler under uppspelning hörs nästa gång raden spelas. Stopp tystar trackerpoolerna. F12 stoppar också provspelningen. F2 och Edit på en FX-lane ska behålla pågående uppspelning och position. F5 växlar start och stopp i båda vyerna. Patchvyn har även en Play/Stop-knapp och mellanslag öppnar fortfarande biblioteket. Under uppspelning kan man öppna tilldelade FX-patchar men inte ändra routing. Ändrade reglage ska nå alla spelande tracks och FX-instanser av patchen vid nästa ljudblock med bevarat tillstånd. Vid ändring av graf eller kod byts bara berörda instanser, hållna noter återstartas och effektminnet för bytta grafer börjar om. Övriga tracks och transport fortsätter. Ljudtråden ska inte allokera eller frigöra pooler.

Klick väljer rad, track och kolumn. Esc växlar edit mode. Caps Lock skriver OFF och Delete tömmer cellen i edit mode. Båda använder line jump. Ny not på en befintlig not behåller velocity. Vänster och höger går runt mellan första och sista kolumnen. Line jump börjar på 1 och kan ställas från 0 till 63. BPM kan ändras vid stopp mellan 30 och 300. Trackerfilen sparar pattern, tempo och tillhörande patch tillsammans, oberoende av originalfilerna.

### Patchpool i trackern

Trackhuvudet visar patchnummer. Klick på rubriken väljer spårets notkolumn. Markörens spår styr provspelning och vilken patch F2 öppnar. Byte till en annan patch avbryter föregående provspelning. Vid återgång till Tracker gäller ändringarna alla spår med samma patch. Varje spår har egna voices även när koden delas.

Högerpanelen visar projektets patchar med nummer, namn och antal spår som använder dem. Klick tilldelar vald patch till aktuellt spår. New skapar en ny startpatch. Copy skapar en fristående kopia med aktuell graf och reglage. Båda tilldelar resultatet till aktuellt spår. Patchar utan spår finns kvar. Tilldelning, New och Copy görs vid stopp. Spårbyte för provspelning fungerar även under uppspelning. Sökning filtrerar på nummer eller namn utan att ändra tilldelning. Enter väljer första träffen. Dubbelklick på en patchrad vid stopp öppnar namnet för redigering. Skriv ett nytt namn och bekräfta med Enter. Esc avbryter namngivning eller sökning. Textinmatning ska varken spela noter eller skriva i patternet.

Save Song version 2 lagrar hela patchpoolen i projektets ordning, inklusive oanvända patchar. Äldre låtar i version 1 med ett instrument läses som en delad patch. Ogiltiga referenser, antal eller grafer ska avvisas innan aktuell låt ersätts. Fristående patchfiler påverkas inte.

### Redigerbar låtsekvens

New lägger in ett tomt pattern direkt efter vald position. Duplicate infogar en delad referens på samma sätt. Den nya positionen väljs. Unique kopierar ett delat pattern för den valda positionen. Upp och ned flyttar vald position ett steg. Remove tar bort positionen och väljer nästa eller sista kvarvarande position. Minst en position behålls. Strukturändringar görs vid stopp. Visa position, pattern-ID, namn, färg och antal användningar. Klick väljer position utan att flytta spelhuvudet.

Mellanslag spelar hela sekvensen från första positionens rad 0 och loopar från slutet. Utanför edit mode följer vyn spelhuvudet. I edit mode kan en annan position redigeras. Spelraden visas även i andra referenser till samma pattern. En celländring under spelning gäller alla delade referenser vid kommande radgränser. Spara hela sekvensen med delningen intakt och läs även äldre låtar med en position.

### Sektioner i låtsekvensen

Section skapar en namngiven, färgad rubrik vid vald sekvensposition. Sektionen omfattar positionerna därifrån fram till nästa rubrik eller låtens slut. Rubriker hör till positioner, oberoende av delade patterns. Klick på rubrikens namn öppnar samma dialog för ändring. Enter bekräftar och Esc avbryter. Remove i dialogen tar bara bort rubriken.

Plus eller minus på rubriken fäller ut eller ihop sektionen. Visa antal positioner och markera om den innehåller spelhuvudet eller markören. Hopfällning påverkar inte urval, uppspelning eller timing. Hjulet över sekvensen ska kunna nå alla rubriker även när de flesta positioner är dolda. Nya och duplicerade positioner infogas i samma sektion utan att kopiera rubriken. Upp och ned byter patternreferenser inom eller mellan sektioner och lämnar rubrikerna på plats. Vid borttagning av en sektions första position flyttas rubriken till nästa kvarvarande position i samma sektion. En tom sektions rubrik försvinner.

Spara rubrikernas startpositioner, namn, färger och fällningsläge med projektet. Äldre låtar saknar rubriker och öppnas som tidigare. Avvisa dubbla startpositioner, tomma namn och referenser utanför sekvensen.

### Två patternpooler vid export

Dela upp varje projektpattern per track och sedan i lika långa block. Varje track får en egen sekvens av referenser till gemensamma pooler. Deduplicera identiska block även mellan tracks och behåll tidsordningen. En blockgräns skapar aldrig en egen trackerhändelse.

Exportören väljer blocklängd automatiskt. Användaren arbetar bara med projektets patternlängd. Exportens blocklängd är ingen projektinställning och behöver aldrig anges vid export.

**Förslag:** Prova blocklängder som delar projektets patternlängd. Bygg om båda poolerna och tracksekvenserna för varje kandidat. Välj den minsta packade helheten inklusive sekvenser och spelarkod.

Ett projektpattern med 64 rader och två tracks kan vid 16 raders block exempelvis ge följande sekvenser. N och V betecknar poolerna.

~~~text
Track 0   N0  N1  N0  N1
Track 1   N0  V0  N0  V1
~~~

Här lagras fyra olika block för åtta referenser. Klassificera varje block separat.

1. **Notes** innehåller block där alla noter har full styrka. Spelaren kan anta velocity 128 vid note-on.
2. **Notes + velocity** innehåller block med minst en not med lagrad velocity 1–127.

| Använda pooler | Kod i spelaren |
|---|---|
| Endast Notes | Ingen läsning av velocitydata |
| Endast Notes + velocity | Läs alltid formatet med velocity |
| Båda | Välj format utifrån patternreferensen |

Om inga använda patchar läser velocity kan exportören utelämna all velocitydata. Projektfilen behåller användarens värden.

## 3. Voice management

Ett track har högst en hållen not. Äldre voices får fortsätta i release samtidigt. Ackord kan spelas på flera tracks som delar patch.

Varje voice har not, velocity, gate, trigger, aktivstatus och eget DSP-tillstånd. Tracket håller reda på sin senast hållna voice.

| Händelse för en voice | Gate | Trigger |
|---|---:|---:|
| Första samplet vid note-on | 1 | 1 |
| Fortsatt hållen not | 1 | 0 |
| Första samplet vid note-off | 0 | 1 |
| Fortsatt release | 0 | 0 |

Vid notbyte med skilda voices får den gamla voicen note-off och den nya note-on på **samma sample**. OFF utan hållen not gör ingenting. Redan släppta voices triggas inte igen.

Gate behåller sitt värde tills nästa händelse. Alla noder i en voice ser samma gate och trigger. Trigger rensas först efter att samtliga noder i den voicen har körts för samplet. Motorn behöver aldrig leta upp enskilda envelopes.

### Gemensam kapacitet och round-robin

Kompilatorn analyserar hela låten och väljer samma kapacitet för alla instrumenttracks, högst 16 voices per track. Behöver ett track fyra voices vid något tillfälle och övriga högst tre får varje track fyra egna platser. Effect lanes har fortfarande en enda permanent voice.

Varje track har en egen round-robin-räknare. Varje note-on tar nästa plats i turordning, även om den fortfarande är aktiv. OFF flyttar inte räknaren. Vid återanvändning behålls DSP-state. Kodnoder använder gate och trigger för att själva återställa valda värden. State initieras när spelaren skapas.

**Förslag för analys:** Provrendera låten med 16 platser och registrera hur många efterföljande note-on på samma track varje voice överlever. En lång release kan överleva flera korta noter. Därför räcker det inte att räkna samtidigt aktiva voices för round-robin. Kontrollera vald kapacitet genom ny rendering eftersom bevarat state kan påverka livslängden. Rapportera om en aktiv voice skrivs över vid taket.

När samma plats återanvänds direkt har note-on företräde. Under release behåller voicen sin ursprungliga not och anslagsstyrka. OFF är en händelse med velocity noll och ändrar gate och trigger.

### Liveförhandslyssning

Startprogrammet visar ett fristående instrument med klaviatur och oscilloskop. Vid start visar det ett tyst referensprov av A-4. Vid spelning visar det signalen från VM:n. Utan ljudenhet finns samma visuella provspelning. F12 tystar instrumentet. I Patch öppnar mellanslag modulsökningen. Esc stänger förhandsfönstret på rotnivån när ingen editor eller sökning är öppen. I detta läge ska även korta tryck mellan två bildrutor eller mellan två ljudbuffertar ge både note-on och note-off.

Fristående provspelning tillåter flera hållna tangenter samtidigt, med 16 platser och round-robin. Varje fysisk tangent eller kombination av MIDI-kanal och tangent har egen identitet. När en plats återanvänds får en gammal tangentuppsläppning inte släppa den nya noten. Fokusförlust släpper datortangenterna men lämnar MIDI orört. Panik tystar samtliga voices.

I förhandslyssningen motsvarar MIDI 60 C-4 (notkod 49). MIDI 12–127 stöds. MIDI note-on med velocity noll behandlas som note-off före trackeromvandling. MIDI-velocity 1–127 divideras med 128. Datortangentbordet börjar på oktav 4 med full styrka. Ljudutgången begränsas till −1…1 efter summering.

### Livslängd

`aout` (active out) låter patchen ange om voicen behöver köras vidare. En volym-envelope kan exempelvis hålla voicen aktiv tills release är klar. Även effect lanes utvärderar `aout`. Tyst insignal får aldrig i sig avbryta en effekts release.

**Förslag:** Visa kryssrutan *Håll voice aktiv* på varje nod med `aout`. Spara valet per nodinstans i patchen. Kombinera markerade utgångar med logiskt OR varje sample. Behåll ljudet från sista samplet. Ett avmarkerat `aout` påverkar inte livslängden, men nodens vanliga signaler fungerar som tidigare.

Om bara noderna 0 och 3 har `aout` kan de få bit 0 och 1 i en kompakt mask. Då väljer `0b01` första noden, `0b10` andra och `0b11` båda. Knyt valet till stabila nodreferenser så att omsortering inte ändrar urvalet. Vid export kan kompilatorn generera enbart de valda bidragen och utelämna masken.

Om ingen utgång är markerad följer voicen gate, även när patchen helt saknar `aout`.

## 4. Effect lanes och sends

Lane 0 finns alltid och är master out. Bara dess slutresultat går till den fysiska stereoutgången. Övriga lanes kan skicka vidare till andra lanes. Varje lane har två ackumulatorer, vänster och höger. Alla sends adderas kanalvis.

Destinationen tillhör sektionen. Ett track eller en effektsektion skickar sitt stereobidrag till en vald lane. Master skriver till fysisk utgång. Patchen innehåller inga lane-ID:n. Två lanes får använda samma patch men har alltid egna ingångsackumulatorer, destinationer och DSP-tillstånd.

~~~text
Track A (patch 3) ──▶ Lane 2 (delay) ──┐
Track B (patch 3) ────────────────────┴──▶ Lane 1 (reverb) ──▶ Lane 0 (master) ──▶ L/R
~~~

### Routing i trackern

F4 växlar mellan pattern och routing. Flikarna i §25 väljer sida direkt. Det finns ingen separat mixer eller mixreglage per spår. Visa spårens namn, färg och destination. Vid stopp väljer ett klick på spårnamn eller destination spåret för förhandslyssning. Spårens destinationer är FX-lanes inklusive Master (FX 0). Global-lanes kör separat enligt §11. Vänster- och högerklick på destination går framåt och bakåt med wrap. Master har fast fysisk utgång. Visa tydligt om en väg inte når Master. Routing sparas i låten. Under uppspelning kan man granska men inte ändra routing.

Vid stopp skapar + FX en ny FX-lane med egen redigerbar stereopatch och Master som destination. Visa hur tracket kopplas dit. Även Master kan få en ny patch. Varje FX-lane kan välja patch ur poolen eller tom genomgång. Edit öppnar grafen och F2 återgår till routing med valt instrument. Ny FX-patch har ett nivåreglage (−1..1, standard 1, negativa värden inverterar polariteten). Vid stopp kan man ta bort valfri FX-lane utom Master. Koppla om dess inkommande tracks och lanes till Master, behåll patchen i poolen och bevara alla andra referenser genom omnumrering.

Tangentbord och MIDI ska i trackern höra valt tracks routing inklusive Master även vid stopp. Ändringar av routing och återgång från patchredigering ska höras utan att låten behöver startas. Under uppspelning summeras förhandslyssningen med spåren före FX-bearbetning. När routing visas får provspelning och cellkommandon inte ändra underliggande pattern, även i edit mode. Under FX-redigering spelar tangentbordet valt tracks instrument genom dess routing. Visa vilket track som provspelas och varna om dess signal inte går genom den redigerade patchen till Master. Att öppna Edit ska bevara effektminnet. Reglageändringar ska nå alla förhandslyssningens instanser av samma FX-patch utan att återställa lane-minnet. Undvik allokering och frigöring i ljudtråden.

För varje cykel fördröjs utgången från den lane som har högst projektindex i cykeln. Visa fördröjningen på denna förbindelse. Även en lane som skickar till sig själv får ett samples fördröjning. En sluten cykel har ingen väg till Master.

### Renderingsordning per sample

1. Nollställ lane-ackumulatorerna. Behåll DSP-tillståndet.
2. Applicera aktuella trackerhändelser.
3. Kör aktiva track-voices och summera deras sends.
4. Bearbeta lanes i beroendeordning för signaler från aktuellt sample. Före varje lane-patch sätts dess `active = true` och `gate = true`, även på master som körs sist.
5. Skriv masterpatchens vänster- och högerresultat till ljudutgången.

Cirkulär routing är tillåten. Kompilatorn bryter varje cykel med en implicit fördröjning på ett sample. Lagra återkopplingen i separata voice-slots som överlever nollställningen av ackumulatorerna. Läs föregående värde innan det ersätts. Välj återkopplingskanter före intern omnumrering enligt routingregeln ovan.

En tom lane, inklusive master, släpper igenom stereo oförändrad.

Patchen behandlar `aout` som vanligt. Även om `active` blir falskt körs patchen nästa sample eftersom motorn då sätter båda flaggorna till true igen, oberoende av insignalen. Detta återställer inte DSP-state.

En lane har trigger av, note 0 och normaliserad velocity 1. Dess enda voice börjar med nytt minne vid uppspelningsstart. Stereo läses via `audioin` och skrivs via `audioout`. Vänster och höger adderas separat enligt OUT nedan. En tilldelad patch utan ljudutgång ger tystnad.

### OUT och sektionsrouting

`OUT` adderar stacktoppens värde till sektionens destination utan nivåändring. Operanden väljer endast kanal. Två olika stereovärden skrivs var för sig. `audioin` läser aktuell lanes summerade vänster- och högerkanal.

| Instruktion | Bidrag |
|---|---|
| `OUT 0` | Vänster |
| `OUT 1` | Höger |
| `OUT 2` | Samma värde till båda |

**Öppet:** Hur stackplaneraren kodar POP. Destinationen påverkas aldrig av stackhanteringen.

## 5. Visuell patchning

Alla vanliga signaler är flyttalsvärden. Vilken signalutgång som helst kan kopplas till vilken signalingång som helst, inklusive audio-rate FM och modulation av en modulationssignal. Inga kabeltyper begränsar användaren. En `in` är en ren signalport utan reglage eller startvärde. Utan kabel läser den implicit konstanten +0.0 utan synlig nod eller kabel och utan egen plats i stackspelarens voice-minne. Flera anslutna signaler summeras. Efter sista kabeln återgår signalen till noll. För `modin` styr reglaget i stället modulationsdjupet enligt §6 och är redigerbart även med ansluten kabel.

Återkoppling fungerar utan synlig Delay1-nod. Kompilatorn tilldelar en minnesplats per fördröjd signal i respektive voice. `LOAD i` läser förra samplet före skrivning. `STORE i` sparar stacktoppen, med eller utan POP. Platser numreras från 0. Samma princip används för återkoppling mellan lanes.

### Platt patchdesigner

Patch är den enda vyn för nodredigering. Visa och ändra reglage i noddialogen enligt §27. Ta bort Panel, fristående kontroller, grupper, delade modulinstanser och tillhörande kommandon. Visa Compact i grafen och behåll nodbibliotek med sökning, favoriter, miniatyrer, taggar, egna bilder och sparade enskilda noder. En infogad nod är en instans enligt §29. Äldre patchar och låtar ska öppnas som platta grafer med bibehållna noder, värden, kablar och ljud. Ignorera utgångna layout- och gruppfält. Trackern kan fortfarande dela hela patchar mellan spår.

### Moduler

Patchdesignern innehåller Oscillator med sinus och sågtand, LFO, ADSR-envelope, Mul, Add, filter och stereoutgång. Den startar med en spelbar graf. Användaren kan flytta noder, lägga till och ta bort moduler, koppla ihop portar, ta bort kablar och justera parametrar medan instrumentet spelas. En exakt likadan kabel kan bara läggas till en gång.

Parameterändringar bevarar pågående DSP-state. Vid ändrad koppling eller moduluppsättning byggs en ny graf utanför ljudtråden. Hållna noter startar om på den nya grafen vid nästa ljudblock. Ett misslyckat bygge lämnar den spelande grafen orörd.

Den fristående designern sparar grafen, modulernas inställningar, kablar och placeringar i en versionsmärkt patchfil. Ogiltiga referenser och parametervärden avvisas innan aktuell patch ersätts. Detta är separat från projektfilens första version.

- **Primitiver** ger grundoperationer som Add, Mul, Sin, Fract, Phasor, Noise och Delay1.
- **Kodnoder** beskriver beräkningar och eget tillstånd i DSP-språket.

### Projektets nodtyper

Library har en sökbar Project-lista över nodtyper som används i projektets instrument och FX-patchar. Visa namn och antal nodinstanser, räkna varje patch en gång även när flera tracks använder den. Infoga nya instanser av vald typ. Efter godkänd kodändring uppdateras projektpoolen direkt. Utan explicit typidentitet återanvänder samma normaliserade DSP-program en typ enligt §29. Ignorera kommentarer, blanksteg, lokala namn och typens label. Bevara port- och parameternamn, ordning, deklarationer, typer, konstanter, operationer och bieffekter. Instansvärden, utseende och kablar ingår inte i typidentiteten.

DSP får ha ett frivilligt direktiv `label "Osc";` på toppnivå. Använd explicit label, annars ärvt typnamn, filnamn utan ändelse eller Code. Vid namnkonflikt får nästa unika typ suffix #2, #3 osv. Apply behåller typens namn om inget nytt anges. Namnfältet i noddialogen redigerar namnet för typens alla instanser. Enter bekräftar och Esc avbryter. Spara namn och källkod i projektet så att det kan öppnas utan externa filer.

Apply på en befintlig nod berör samtliga instanser av typen enligt §29. Högerklick på en projekttyp erbjuder Edit All Instances. Visa tydligt gruppredigering i kodeditorn. Bekräfta först efter validering av samtliga berörda patchar, inklusive kablar och kompilering. Bevara individuella reglagevärden på kvarvarande kompatibla portar. Fel eller avbrott lämnar projektet oförändrat. Fabriksbiblioteket och externa filer ändras aldrig. Exporten använder projektets typidentitet före konstantvikning enligt §7. Ge namngivna rutiner läsbara, unika NASM-alias som OP_OSC och OP_OSC_2. Typnamn får aldrig ändra ljud eller hindra delning av identisk kod.

### Redigerbara biblioteksnoder

Fabriksnoder är redigerbara DSP-mallar. Ändringar av kod och reglage i en infogad kopia påverkar varken mallen eller tidigare kopior. Exportören får dela kod utan att det ändrar projektets referenser.

### Delay / Reverb

Den gemensamma fabriksnoden Delay enligt §77 ersätter Delay / Reverb, Chorus, Flanger och Phaser. Koppla Stereo In till `l` och `r`, samt `left` och `right` till Audio Output.

### Stereonoder för effect lanes

Biblioteket ska erbjuda två redigerbara DSP-mallar så att användaren kan koppla effekter på en lanes summerade stereosignal utan att skriva kod. Kanalordning och sektionsrouting följer §4.

**Stereo In** läser aktuell lanes signal och exponerar två separata kabelutgångar.

```c
audioin l, r;
out left;
out right;
left = l;
right = r;
```

**Audio Output** tar två separata kabelingångar och skriver till sektionens stereoutgång.

```c
in left;
in right;
audioout l, r;
l = left;
r = right;
```

Ny FX i §4 öppnar en färdigkopplad kedja med Stereo In, en redigerbar kodnod med gemensamt nivåreglage för båda kanalerna och Audio Output. Användaren kan exempelvis koppla varje kanal genom ett eget SVF mellan Stereo In och Audio Output. Behåll befintlig Output som **Mono Output** med samma nivåreglage och samma signal till båda kanalerna.

### Oscillator och kompakt ADSR

Osc och LFO använder samma fabriksprogram för nya noder. LFO är en genväg till Osc med Mode Hz, 4 Hz och level 0,25. Osc börjar i Note. Båda använder eget tillstånd per voice. Behåll tidigare sparade LFO med deras ursprungliga beräkning och reglage. Utöka äldre fabriks-Osc med exakt åtta värden med de nya standardvärdena, utan att flytta portindex. Ändra aldrig egna DSP-källor. Alla reglage och kabelportar ska kunna nås utan överlapp i startpatchen.

Efter de åtta ursprungliga raderna följer mode (Note, Hz, Sync), hz (logaritmiskt reglage 1/64…16384, standard 4), width (normaliserad 0,5), pwm (signalingång) och start (normaliserad fast startfas 0). Note följer formeln nedan. Hz använder hz och Sync använder BPM / 60 gånger 2 upphöjt till ((semitones + cents / 100) / 12). I båda fallen multipliceras frekvensen med exp2 av samma begränsade ratiomod som i Note. Perioden i Sync följer tempo, utan att fasen låses till låtpositionen. Se §70 för äldre Division.

Vid note-on startar fasen om med tidigare slumpade offset plus start i perioder. Behåll ordningen på tidigare slumputtag. Square och Triangle använder §6 med samma fasmodulation som Sine. Pulse ger +1 under första andelen av perioden och annars −1. Andelen är width + pwm begränsad till 0…1. Noise drar ett nytt random() per sample. S&H drar ett nytt värde vid anslag och varje varv av grundfasen, högst en gång per sample, oberoende av Phase Mod. Alla vågformer multipliceras med level. Inaktiva bruslägen får inte förbruka slumptal.

Oscillator ersätter Sine och Saw. Biblioteket hittar den via båda namnen. De första åtta reglagen är ratio, level, wave, phasemod, semitones, cents, offset, ratiomod. Ratio är en kontinuerlig `param f32` enligt §74.2 med visningsskala 0…16, standard 1 (DSP-värde 1/16). Level är en parameter med standard 1 och reglage 0…1. Wave är en heltalsväljare för Sine (0), Saw (1), Square (2), Triangle (3), Pulse (4), Noise (5) och S&H (6). Semitones (±48) och cents (±100) är heltalsparametrar. Offset är en `uparam` med DSP-skala 0…1. Stämning, offset och modulationsdjup börjar på noll.

Phasemod och ratiomod är separata `modin` enligt §6. Frekvensen är `440 * (ratio * 16) * exp2((note - 58 + semitones + cents/100.0)/12.0 + ratiomod)`. Begränsa ratiomod till ±32 oktaver före exponentberäkningen. Ett modulationsvärde på 1 dubblerar frekvensen. Vid note-on väljs startfas offset * random() en gång. Öka fasen med frekvens/SR före avläsning. Phasemod adderas i perioder vid avläsning utan att påverka ackumulatorn. Sine och Saw använder samma fas modulo en period. Signalen är sin(TAU * fas) eller 2 * fas - 1, multiplicerad med level.

Filter är ett tvåpoligt SVF med raderna signal, cutoff, q, mode, fm och rm i den ordningen. Signal är en vanlig ingång. Cutoff är en heltalsparameter i Hz (20…20000, standard 2400). Q styrs av en kontinuerlig `param f32` enligt §74.3 med etiketten Resonance och skala 0…1, standard 0,09375. Mode är en heltalsväljare för LP, HP, BP och NOTCH i ordning 0…3. Använd samma integratorminnen vid lägesbyte. Notch är LP + HP.

Fm och rm är `modin` för frekvens och resonans, båda med startdjup noll. Frekvensen är `cutoff * exp2(4 * fm)` begränsad till 20 Hz…0,49 * SR. Effektivt Q är `0.5 * exp2((q + rm) * (128.0 / 24.0))` begränsat till 0,5…20. Varje ökning med 24 steg på Resonance dubblerar Q. Standardvärdet ger Q = 1/√2. Begränsa frekvensexponenten till ±16 och Q-exponenten till 0…6 före exp2 för extrema modulationssignaler.

Under utvecklingen före första release kan fabriksnodernas portuppsättning och filformat ändras utan migrering. Nya fabriksnoder ska använda sina DSP-deklarationer för reglagen även innan användaren öppnar Edit.

Alla fabriksnoder kan öppnas med Edit DSP i noddialogen. Oscillator, ADSR och SVF har fullständig DSP-källkod i varsin .dsp-fil. Reglagevärden sparas per instans och DSP-kod delas enligt §29. Oförändrade portnamn behåller fabriksintervall och väljare. Parametrar utan kabel kan regleras i noddialogen men inte anslutas. Även vid kodredigering tillåts totalt 16 rader, högst sex med kabel.

Envelope är en kompakt ADSR med fyra reglage i ordningen attack, decay, sustain, release. Vid note-on börjar linjär attack från noll till ett. Därefter går nivån linjärt till sustain och hålls där. När gate släpps går nivån linjärt från aktuell nivå till noll på angiven releasetid, även under attack eller decay. Tider anges i sekunder avrundade till närmaste sample med minst ett och högst 2 147 483 647 samples per steg, sustain i intervallet 0–1. Standard är 0,01 s, 0,1 s, 0,7 och 0,25 s. Utgången multipliceras med velocity. aout är sann medan gate är hög eller nivån är positiv. Fabriksnoderna använder DSP-språket.

Gamla AR-noder får sustain ett, tidigare attack och release samt standardvärdet för decay. Nya inställningar ska följa med vid sparning.

### Redigering av kodnoder

DSP-editorn fyller hela fönstret och döljer tillfälligt klaviatur och statusfält. Antalet synliga rader och kolumner följer fönstrets storlek. Klick och rullning följer samma textyta och markören förblir synlig vid storleksändring.

I Patch kan användaren lägga till Code och öppna dess källkod igen från noden. Startkoden har en ingång och en utgång. Under redigering styr skrivtangenterna textfältet. Redan hållna tangenter kan släppas. Esc avbryter och Ctrl+Enter kompilerar utkastet. Ett fel visar rad och kolumn när kompilatorn har dem. Utkastet är kvar för rättning och senast fungerande patch fortsätter spela.

Designern ska stödja upp till sammanlagt åtta synliga `in` och `modin` och flera namngivna `out` per kodnod, utöver implicita signaler som `audioout`. Portarna visas i deklarationsordning. Varje kabel identifierar sin källnod och namngivna utgång. Kopplingen ska följa utgångens namn vid omordning och bevaras vid sparning och återläsning. Nya reglage får deklarerade standardvärden. Vid omordning följer värden och kablar ingångens namn. En ansluten port får inte försvinna utan att användaren först kopplar loss det. Källkod och inställningar bevaras i patchfilen. Filer med inkompatibla portuppsättningar kan avvisas.

Tecken och redigeringskommandon behandlas i inmatningsordning även inom samma bildruta. Ctrl+Enter kompilerar en gång per nedtryckning utan att infoga radbrytningar. Ctrl+A markerar allt, Ctrl+C/X/V kopierar, klipper ut och klistrar in och Ctrl+Z ångrar. Källtexten får vara högst 64 KiB UTF-8. Den spelbara designern kontrollerar grafens sammanlagda arbets- och minnesbudget för alla 16 voices före bytet.

F1 eller Help öppnar en lokal svensk DSP-referens i kodeditorn. F1, Esc eller Tillbaka återgår till utkastet. Ämnen väljs med klick eller piltangenter. Hjälpen bevarar text, markering, ångrahistorik och felmeddelande. Skrivtecken och Ctrl+Enter i hjälpen får inte ändra eller tillämpa koden. Visa ingångar, utgångar, typer, minne, operatorer, funktioner, voice-händelser, felsökning och kopierbara kompletta exempel som kompilerar i Code. Samma referens ska kunna läsas som [Markdown](docs/dsp.md). Exemplet Envelope ska ge samma ljud och röstlivslängd som fabriksmodulen vid dess standardvärden.

### Modulbibliotek och miniatyrbilder

Nodbiblioteket visas i patchens sidopanel enligt §26. Mellanslag i Patch öppnar snabbsökningen vid pekaren. F12 är panik även i biblioteket. Medan sökningen är öppen går text till sökfältet, upp och ned väljer träff, Enter infogar vid öppningspunkten och Esc stänger. Sökningen tar emot tecken även i samma bildruta som öppningskommandot. Matcha namn, kategori och taggar utan hänsyn till skiftläge.

Visa fabriksnoder, egna noder, favoriter och senast använda noder. Behåll favoriter, senaste användning och inlästa filer under sessionen. Visa en rullbar lista med proportionerligt skalade, cachade miniatyrer av noder i Expanded. Även noder med många portar ska kunna förhandsvisas. Vid hovring visas nodens reglage, portantal och uppskattade kostnad.

Save Node sparar en markerad nod som en egen fil med kod, aktuella värden och metadata utan kablar. Load Node läser en enskild nod. Filnamnet blir nodnamn i biblioteket. Infogning skapar en instans enligt §29. Projektet ska gå att öppna utan originalfilen. Felaktiga filer och misslyckad kompilering lämnar den spelande patchen intakt.

### Egna bilder och taggar i biblioteket

Högerklick på en modul i bibliotekets lista öppnar redigering. Taggar separeras med kommatecken. Ta bort tomma taggar, trimma blanksteg och behåll första stavningen vid dubbletter oavsett skiftläge. Högst 12 taggar med högst 24 tecken vardera. Sökningen tar med användarens taggar. Enter eller Apply bekräftar, Esc avbryter utan ändringar. Ett nedtryck av Enter eller Esc utför högst ett kommando även om tangenten hålls nere vid vybytet. Auto återställer den genererade bilden. Egna bilder ersätter listans miniatyr, medan hovring fortfarande visar den verkliga noden.

PNG och JPEG upp till 16 MiB och högst 4096 pixlar per sida importeras proportionerligt utan beskärning till högst 320 × 200. Spara den förminskade bilden inbäddad som PNG. Felaktiga och för stora bilder avvisas utan att ersätta föregående bild. Äldre filer saknar egna bilder och taggar.

Bilder och taggar sparas i patchar och nodfiler, oberoende av originalbilden. Ändringar av fabriksobjekt och inlästa filer gäller sessionen. En infogad nod får med sig mallens metadata. Redigeringen skriver aldrig automatiskt över en inläst fil.

### Fönster och arbetsyta

Startstorleken är 1280 × 800 när skärmen tillåter det. Fönstret kan storleksändras, maximeras, återställas och minimeras via operativsystemet. Större fönster ger mer arbetsyta i Patch med oförändrad zoom. Klaviatur och status följer nederkanten. Under 1120 × 690 logiska pixlar skalas innehållet proportionerligt så att hela gränssnittet förblir åtkomligt. Muskoordinater följer samma omvandling. Fönsterändringar ändrar inte patchen eller MIDI-uppspelningen.

### Noder i schemat

Grafen visar Compact enligt §27 med modulnamn och namngivna portar. Miniatyrer visar fullständiga kontroller i Expanded. Äldre visningslägen ska fortfarande kunna läsas.

### Arbetsflöde i editorn

1. Bygg på en zoombar arbetsyta med modulbibliotek, kablar och direkt medhörning via MIDI eller tangentbord.
2. Dubbelklicka på noden för att justera värden eller öppna Edit DSP för DSP-koden.
3. Spara enskilda noder i biblioteket och återanvänd dem i andra patchar.

Editorn bör visa patchstorlek, uppskattad motorkostnad, packad storlek, minne och stackdjup. Skilj uppskattningar från faktiska mätningar. Visa gärna vad första användningen av en ny DSP-rutin kostar.

### Signalportar och Mul

Mul ersätter Gain och beräknar `value = a * b` med två signalportar. Startpatchen kopplar Oscillator till a, ADSR till b och Mul till Mono Output. Nivåer, ADSR-tider och sustain samt äldre LFO rate och depth är parametrar. Code börjar med en genomgående signal. Högst 16 rader ryms för signalportar och reglage tillsammans.

## 6. DSP-språk

`BPM` är ett skrivskyddat flyttalsvärde med projektets tempo, även vid stopp. Utan projekt används 125. För kompatibilitet med äldre kod har ett uttryckligen deklarerat lokalt namn BPM företräde. Vid tempoändring ska förhandslyssning och FX följa det nya tempot vid nästa ljudblock med bevarat tillstånd. Använd samma projekttempo för stackspelare och låtexport enligt §7.

### Heltalsfas

En fas lagras i en vanlig int vars bitar representerar ett osignerat varv modulo 2³². Fasargument kräver int. Alla funktioner är rena och fungerar även i konstanta uttryck. Faser skrivs tillbaka med explicit tilldelning.

- `phaseadd(p, delta)` ger int. Addera de låga 32 bitarna av delta i varv enligt afracts 32.32-konvertering till p med omslag. Delta konverteras till float. Ogiltig delta ger oförändrad fas.
- `phasefloat(p)` ger de översta 24 bitarna osignerade gånger 2⁻²⁴ som float i [0,1).
- `phasesin(p)` ger sinus av signerad p gånger (TAU × 2⁻³²), med argumentet avrundat till float före sin.
- `phasesaw(p)` ger float av signerad (p XOR 0x80000000) gånger 2⁻³¹. Start vid −1, noll vid halvt varv.
- `phasesquare(p)` ger +1.0 under första halvan och −1.0 under andra halvan.
- `phasetri(p)` ger abs(signerad p) × 2⁻³⁰ − 1 i float med avrundning efter multiplikationen. Start vid −1, topp vid halvt varv.

Fabriks-Osc använder floatfas enligt §101. Behåll heltalsfunktionerna för uttryckliga DSP-källor och övriga noder. Ändra inte användarens egna DSP-källor. I exporten ska konstanta hela varv kunna elimineras och oanvända vågformer försvinna.

Deklarationen `param namn = 1;` ger ett skrivskyddat reglage utan signalport. Initialvärdet är valfritt och annars noll. Parametrar och ingångar numreras tillsammans i deklarationsordning för realtidsstyrning. Grafkopplingar till param avvisas. En kodnod tillåter högst åtta kabelingångar och totalt 16 rader för portar och reglage. En sjuttonde rad eller nionde kabelingång avvisas utan att ersätta spelande kod.

Funktionen random() ger ett nytt pseudotillfälligt floatvärde i [-1,1] vid varje anrop. Använd ett signerat 32-bitars tillstånd per spelare. Multiplicera det kombinerade fröet (efter nollersättning) med 0x9e3779b9 en gång för att sprida små frön. Vid varje dragning beräknas tillståndet som 125 gånger föregående tillstånd plus 1. Båda beräkningarna har omslag modulo 2^32. Tolka de övre 16 bitarna som ett signerat heltal och skala med 2^-15. Export startar med frö 1 vid varje rendering. För uttryckliga 64-bitarsfrön kombineras halvorna med XOR och noll ersätts med 1. Alla noder, voices, tracks och effektsektioner inom en spelare delar en generator i körordning. Separata spelare är oberoende. En fristående voice räknas som en egen spelare. Nya noter även på återanvända voices ska kunna få olika startfas. random() får inte användas i rena funktioner. Ingen allokering eller låsning under rendering.

Ett litet C/Rust-inspirerat språk kompileras till samma mellanrepresentation (IR) som grafen. Signaler är implicit `f32`. Logiska värden representeras med 0 och 1. Ingen rekursion eller dynamisk minnesallokering i DSP-koden.

| Deklaration | Funktion |
|---|---|
| `in signal;` | Skrivskyddad signalport. Startvärde är syntaxfel. |
| `modin fm "Freq Mod" = 0;` | Synlig modulationsingång med eget bipolärt djupreglage |
| `out value;` | Synlig utgång |
| `float z = 0;` | Lokalt minne mellan samples |
| `gtin gate, trigger;` | Implicita, läsbara signaler från aktuell voice |
| `aout active;` | Implicit bidrag till voicens livslängd |
| `nin note;` | 0 = tom, 1–120 = C-0 … B-9, 255 = OFF. Övriga koder odefinierade |
| `vin velocity;` | Vid note-on avkodas 0 till 128, därefter divideras värdet med 128. OFF har velocity 0. |
| `audioin l, r;` | Summerade stereokanaler |
| `audioout left, right;` | Stereoutgång |

Globala konstanter är `BPM`, `SR`, `DT = 1 / SR`, `PI` och `TAU`. Fas ligger normalt i 0–1 och audio i −1…1 utan automatisk intern klippning.

Språket har `float` och `int` för skalärer och statiskt dimensionerade arrayer med beständiga värden. Loopar har en statisk övre gräns för antalet varv enligt §122. Egna rena funktioner saknar eget state. Alla signaler har samplebaserad semantik. Kompilatorn får återanvända oförändrade resultat om beteendet bevaras.

Standardbiblioteket skrivs så långt som möjligt i DSP-språket, inklusive oscillatorer, envelopes, filter, delay och distortion. Användaren kan öppna och ändra implementationerna. Specialiserade opcodes får ersätta likvärdiga konstruktioner.

### Modulationsingångar med modin

`modin fm "Freq Mod" = 0;` kan även skrivas `modin fm;` när portnamnet ska användas som etikett och startdjupet är noll. `modin` skapar en kabelingång och ett reglage för modulationsdjup (amount). De räknas som en ingång och ett reglage inom nodens gränser. Reglaget följer samma regler för sparning, omordning och realtidsstyrning som övriga reglage.

DSP-koden läser en skrivskyddad `float`. Utan kabel är värdet alltid noll. Med kablar summeras signalerna först och summan multipliceras sedan med djupet en gång per sample. Flera läsningar i samma sample ger samma värde. När sista kabeln tas bort bevaras djupet. Grundparametern är separat och DSP-koden bestämmer hur modulationen används.

```c
in signal;
nparam freq "Frequency" [0, 1] = 0.5;
nparam resonance "Resonance" [0, 1] = 0.25;
modin fm "Freq Mod" = 0;
modin rm "Res Mod" = 0;
float f;
float q;
f = freq + fm;
q = resonance + rm;
```

En oscillator kan på motsvarande sätt använda separata `modin` för fas och ratio. Ingen koppling till en viss grundparameter eller matematisk operation är implicit.

Djupet följer bipolär `nparam` enligt §7 med visningsskalan [−1, 1]. Standardvärdet är 0. Råvärdet är `i8` från −128 till 127 och divideras med 128, vilket ger −1…127/128. Negativa värden inverterar modulationen.

**Förslag:** Tillåt en valfri symmetrisk visningsskala som i `modin fm "Frequency" [-48, 48] = 12;`. Då visas 12 halvtoner och det normaliserade djupet blir 0,25. DSP-koden ansvarar för omvandling till halvtoner.

### Skalär delmängd för den första kompilatorn

Deklarationer står före beräkningarna. Namn är skiftlägeskänsliga och består av ASCII-bokstäver, siffror och understreck, med en bokstav eller ett understreck först. Deklarationsord, kontrollord, inbyggda funktionsnamn och globala konstanter är reserverade. Varje namn deklareras en gång. Kommentarer börjar med `//`. Tal är ändliga flyttal med valfri decimalpunkt och exponent.

Lokala variabler får ett valfritt startvärde i form av en numerisk literal med valfritt tecken. Utelämnat värde betyder noll. Ingångar och globala konstanter är skrivskyddade. Lokala variabler och utgångar kan tilldelas med `=`, `+=`, `-=`, `*=` och `/=`. Satser utförs i källordning. Läsning efter skrivning ser det nya värdet. Villkor skrivs `if uttryck { ... }` med valfritt `else { ... }`. Bara den valda grenen körs.

Prioritet från högst till lägst är parenteser och funktionsanrop, unära `-`, `+`, `!`, sedan `* /`, `+ -`, `< <= > >=`, `== !=`, `&&`, `||`. Binära operatorer på samma nivå grupperas från vänster. Noll är falskt. Funktionerna `sin`, `abs`, `floor`, `fract`, `afract` och `exp2` tar ett argument, `min` och `max` tar två. Fel i syntax, namn, antal argument eller tilldelningar rapporteras med rad och kolumn från 1.

Kompilatorn ska kunna översätta exemplet nedan med separata bindningar för gate, trigger, lokalt minne, signalutgång och active out.

Exempel på en AR-envelope med linjära steg per sample:

~~~rust
gtin gate, trigger;
param attack = 0.001;
param release = 0.0001;
out value;
aout active;
float level = 0;

if trigger && gate {
    level = 0;
}
if gate {
    level = min(1, level + attack);
} else {
    level = max(0, level - release);
}
value = level;
active = gate || level > 0;
~~~

### Typer, arrayer, loopar och funktioner

- Signaler är fortsatt `float` (f32). `int` är ett signerat 32-bitars heltal. Heltalsliteraler i uttryck har typen int. Decimalpunkt eller exponent ger float. Blandad aritmetik konverterar till float. Två heltal ger heltalsaritmetik med division mot noll. Jämförelser och logik ger heltalen 0 eller 1. `min`, `max` och `abs` behåller operandernas gemensamma typ. Övriga matematiska funktioner arbetar med float.
- `int(x)` trunkerar mot noll och `float(x)` konverterar till f32. Tilldelning från float till int kräver explicit konvertering. Heltal ska behålla sin precision även över 2²⁴.
- `float sum = 0;` och `int n;` har eget minne per voice. `int pos = 0;` och `float buf[64];` bevaras mellan samples. En statisk array har positiv heltalslängd och samma startvärde för alla element. I en nod kan endast lokala variabler vara arrayer.
- Index måste vara int. Direkt angivna index utanför arrayen avvisas vid kompilering. Ogiltiga dynamiska index läser noll och skrivningar lämnar minnet orört.
- `for i in 0..4 { sum += buf[i]; }` kör fyra varv. Räknaren är en skrivskyddad lokal int i blocket. Start, exklusivt slut och valfritt steg följer §122. Noll varv är tillåtet. IR bevarar loopen utan att kopiera kroppen.
- `fn square(x) { return x * x; }` definierar en ren funktion med float-parametrar och ett float-resultat. Kroppen är ett retur­uttryck som bara får läsa egna parametrar och globala konstanter samt anropa inbyggda och tidigare definierade funktioner. Funktioner hör till deklarationerna. Rekursion och läsning av nodens variabler är förbjudna.

### Referens-VM

En kompilerad graf av kodnoder kan delas mellan voices. Varje voice har egna förallokerade variabler, arrayer och arbetsminne. Ingen allokering görs under ett sample. Startvärden sätts när voicen skapas. float, int, deras arrayer och synliga out behåller senaste värdet mellan samples. Deklarera lokala variabler med explicit typ enligt §30. Explicit tilldelning i beräkningarna krävs för nollställning varje sample. Implicita audioout och aout börjar på noll varje sample. Loopräknare börjar om per loop. Kompilatorn får använda temporär lagring när varje läsning föregås av en skrivning i samma sample.

VM:n får notkod, normaliserad velocity, gate, trigger och stereoingång från anroparen. Trigger rensas efter hela grafen. Aktiva bidrag från valda noder kombineras med OR, annars gäller gate. Flera stereo­utgångar summeras kanalvis. Signaler klipps inte.

För kodnodsgrafen följer kompilatorn ingående kablar i stabil nod- och portordning. En kant tillbaka till en nod som redan är på den aktuella sökvägen använder föregående sample, initialt noll. Övriga kanter levererar aktuellt sample. En nod körs en gång per sample även om den har flera mottagare.

Heltalsoperationer räknar modulo 2³² med signerat resultat. Heltalsdivision med noll ger noll. Float följer f32-aritmetik. `int(x)` mättar till heltalsintervallet och ger noll för NaN. `fract(x)` är `x - floor(x)`. `afract(x)` är en valfri 32.32-faswrap. Avrunda x × 2³² till närmaste heltal med jämna halvor, tolka de låga 32 bitarna som osignerade och dividera med 2³² till f32. NaN, oändligheter och värden utanför signerat 32.32 ger noll. Resultatet kan avrundas till 1.0 i f32. Exempelvis ger -1.25 värdet 0.75 och 2⁻³³ ger 0. Behåll exakt fract som standard i befintliga patchar. En graf som överskrider referensmotorns minnes- eller arbetsbudget avvisas innan uppspelning.

Referensmotorns första gränser per voice är 1 000 000 uppskattade arbetsenheter per sample, 4 194 304 lagringsenheter och 32 funktionsanrop i djup. Även tomma noder räknas. Gränserna är skydd mot orimliga projekt och garanterar inte att en graf klarar realtid.

## 7. Kompilering och 4K-export

~~~text
Projekt → expandera moduler → graf + kodnoder → gemensam IR
                                               ├─ Rust-motor för medhörning
                                               └─ 4K-exportör för hela låten
~~~

Kompilatorn ska kunna förenkla konstanta uttryck, ta bort oanvända beräkningar, dela identiska rena uttryck och planera stack och tillståndsminne. Separata tillståndsberoende noder får inte slås ihop enbart för att de har samma parametrar. Sends, slututgångar, nödvändiga state-uppdateringar och `aout` måste bevaras även utan anslutna vanliga utgångar.

Paneler, layout och mätinstrument försvinner vid export. Fasta parametrar kan bli konstanter. Lägre beräkningsfrekvens får inte införas så att exempelvis audio-rate modulation eller en trigger på ett sample går förlorad.

Spelaren använder en liten stackmaskin med instruktioner och operander i samma patchström. Instruktioner för aritmetik, stackoperationer, temporär lagring, DSP, ingångar och sends inkluderas efter behov. Kompilera bara in de vågformer, effekter och trackerfunktioner som det färdiga projektet använder.

### Första stackspelaren

Första delmålet är att sänka befintlig DSP-IR för en eller flera fristående stereonoder till en gemensam variabellång byteström. Varje nod läser samma audioin och summerar slutvärdet i respektive audioout en gång. Varje instans har separat floatminne för beständiga skalärer. Nya röster börjar med deklarerade startvärden. Implicita stereoutgångar börjar på noll varje sample. Okopplade `in` ger noll och fasta parametrar använder deklarerade värden. Ingen kvantisering av godtyckliga DSP-konstanter i detta steg. Välj konstantoperator enligt §37.1 som ersätter tidigare PUSH med osignerad operand i intervallet 0..127. Bevara tecknet på negativ nolla.

Stöd raka uttryck med float, konstanta heltalsuttryck med DSP-språkets typregler, globala konstanter, note, velocity, gate, trigger, audioin, tilldelning, +, −, *, /, min, max, sin, abs, floor, fract, afract och exp2. Avvisa uttryck och bindningar som ännu inte stöds. Ge fel för samplingsfrekvens noll och för mer än åtta samtidiga stackvärden eller 256 minnesplatser. Kompilering får inte lämna en delvis körbar patch vid fel.

Instruktioner är en byte. END avslutar på instruktionsgräns med tom stack. Operander kan innehålla END-värdet. LOAD och STORE har ett byte som slotindex. STORE och OUT tar bort stacktoppen i denna kodning. OUT har en kanalbyte enligt §4. Direkt stereo genomgång ska rymmas på sju byte inklusive END. Tilldelning av samma signal till båda kanalerna via vänster följt av höger = vänster kan använda OUT 2. Ingen allokering per sample. Visa verklig kodstorlek, maximalt stackdjup och jämförelse mot referensmotorn i --probe.

### Villkor och SVF i stackspelaren

Stöd nästlade if och else, även utan else. Noll är falskt. Jämförelserna <, <=, >, >=, ==, != samt !, && och || ger 0 eller 1 och kan användas direkt som villkor eller konverteras till float. Behåll DSP-språkets typer. Behåll exakta heltal även över floatens precisionsgräns. Bara vald gren skriver minne. En synlig out behåller senaste värdet, medan audioout börjar på noll även när grenen som skriver den inte körs. Grenar ska mötas med tom stack. Villkorshopp tar bort testvärdet. Hopplängd är ett osignerat relativt byteavstånd från instruktionens slut, lagrat med två byte little-endian. Avvisa längre hopp än 65535 byte.

Utöver vanlig kompilering med fasta reglage ska en enskild kodnod kunna kompileras med skrivbara parametrar samt läsbar out per voice. Behåll deklarerade startvärden och avvisa okända namn. Kör oförändrad svf.dsp med varierande signal, cutoff, Q och läge utan omstart och jämför utgången med referensmotorn sample för sample för LP, HP, BP och NOTCH. Visa jämförelsen i --probe.

### Slump och OSC i stackspelaren

Med samma uttryckliga 64-bitarsfrö och nodordning ska referensmotorn och stackspelaren ge exakt samma slumpföljd per spelare vid samma körordning. Vanlig konstruktion ger egna startfrön. Varje utfört random() avancerar spelarens generator exakt en gång i uttryckets ordning, även om resultatet skrivs över. En överhoppad gren förbrukar inga slumptal. Återanvändning vid note-on återställer inte generatorn. Stackspelarens RANDOM saknar operand. Slumptillståndet är 32 bitar per spelare oavsett antal noder och voices.

Kör oförändrad osc.dsp i båda motorerna. Jämför sample för sample med samma frö vid notbyten, OFF, återtriggning, ändrat vågformsval, ratio, level, halvtoner, cent, fasmodulation och slumpmässig startfas. Visa jämförelsen i --probe och redovisa slumpminnet separat från floatplatserna. Prova även en graf med kopplade modulationsingångar på OSC och SVF i båda motorerna.

### Grafkopplingar i stackspelaren

Kompilera en icke-tom kodnodsgraf från samma IR och med samma stabila nod- och kabelordning som i referensmotorn. Hela grafen delar en bytekodström med ett avslutande END. Varje nod körs en gång per sample. En kopplad `in` får summan av sina källor före nodens första instruktion. En självkoppling läser föregående sample även om noden skriver utgången innan ingången läses. Flera mottagare delar källans utgång. Första återkopplingsvärdet är noll. Alla noder ser samma trigger. Behåll ursprungligt nodindex för åtkomst till portar, oberoende av körordning.

Vid kompilering från designern blir de aktuella reglagevärdena startvärden för nya voices. Varje voice har egna värden för parametrar samt läsbara out per nod och namn. Avvisa skrivning till alla `in` samt okända noder och portar. För `modin` ändrar en reglageuppdatering djupet även när kablar är anslutna. Referensmotorn och stackspelaren ska följa samma regler i §6. Gränserna för minne och stack gäller hela patchen. Avvisa hela grafen vid en nod som inte stöds. --probe ska köra designerns OSC → SVF → Output med samma frö och reglage i båda motorerna och jämföra stereoutgången sample för sample.

### ADSR och röstlivslängd i stackspelaren

Kör skalära int, typkonverteringar och rena funktioner enligt §6 även i stackkod. Funktionsargument beräknas en gång från vänster till höger, även vid flera eller inga läsningar. Nästlade anrop får använda tidigare funktioner. Begränsa expansionen vid kompilering och avvisa för stora program med fel. Ingen allokering vid rendering.

Efter varje sample är rösten aktiv om minst en vald aout har ett slutvärde skilt från noll. Utan valda aout gäller gate. Även en bortvald aout kan läsas i DSP-koden. Alla aout nollställs före varje sample. Släppsamplet som avslutar rösten ska fortfarande leverera sitt ljud. Kör oförändrad adsr.dsp och hela designerns startpatch i --probe. Jämför stereo och active sample för sample med referensmotorn från note-on till avslutad release. Stackspelaren delar trackerns round-robin och händelsehantering enligt §3. Nya noter kan spelas samtidigt som äldre voices klingar ut. Standardrelease vid 48000 Hz slutar på sample 12000 räknat från OFF med första releasesamplet som ett.

### Arrayer och loopar i stackspelaren

Följ §6 även för int- och floatarrayer och nästlade for-loopar. Varje voice har eget förallokerat arrayminne med deklarerade startvärden. Högst 256 arrayer per patch, separat från de 256 skalära platserna. Tillämpa referensmotorns minnes- och arbetsbudget för hela röstpoolen före allokering. Beräkna index en gång före högerledet även vid sammansatt tilldelning. Behåll loopkroppen en gång med högst 65535 bytes bakåthopp. Visa en stereodelay i --probe och jämför mot referensen över flera varv i ringbufferten.

### Uppspelning och parametrar

Editorn kör i realtid och låter användaren spela instrument från tangentbordet även när transporten står still. Ingen förrendering av hela låten krävs för att spela. Den exporterade spelaren förrenderar låten vid uppstart. Samplingsfrekvens väljs per projekt, normalt 44100 Hz, och är konstant vid export.

### Normaliserade parametrar

#### Planerad syntax för reglage i §6

```c
param type "Type" ["LP", "BP", "HP", "NOTCH"];
param semitones "Semitones" [-48, 48] = 0;
param samples "Samples" [0, 65535] = 32768;
nparam gain "Gain" [0, 2] = 1;
nparam cents "Cents" [-100, 100] = 0;
```

- `param` med heltalsintervall ger en skrivskyddad `int` i DSP. Välj `i8` om hela det deklarerade intervallet ryms i −128…127, annars `u8` om det ryms i 0…255, annars `u16` om det ryms i 0…65535. Avvisa intervall som inte ryms i något av formaten. Semitones blir `i8` och Samples blir `u16`.
- En lista ger en väljare med nollbaserat heltalsindex. Samma intervallregel gäller för indexen. Type blir `i8` och BP ger 1. Ett SVF som lagrar LP, BP, HP och NOTCH i den ordningen kan läsa `buf[type]` direkt.
- `nparam` ger en skrivskyddad normaliserad `float` i DSP. Intervallet och startvärdet anges i editorns enheter. Gain 1 på skalan 0…2 ger 0,5 i DSP. Koden skriver själv `o = signal * gain * 2;`. Cents 0 på den symmetriska skalan −100…100 ger 0 i DSP och koden kan använda `cents * 100`.
- Heltalsreglage och listor använder `i8`, `u8` eller `u16` enligt ovan. Kontinuerliga floatreglage enligt §70 behåller Float32. Namn, alternativtexter och visningsskalor hör till editorn. Ingen automatisk skalning till visningsenheter i spelaren. Begränsningen gäller reglagevärden och påverkar inte godtyckliga DSP-konstanter.

#### Kvantisering

`nparam` lagras alltid som `i8`. Parameterdefinitionen begränsar råvärdet till 0…127 för unipolära reglage och −128…127 för bipolära reglage. Båda använder `råvärde / 128.0` i DSP. Exempelvis ger −128 exakt −1, 0 ger 0, 64 ger 0,5 och 127 ger 0,9921875. Heltalsdeklarerade `param` läses utan division. Editorn ska kunna förhandslyssna med samma kvantisering. DSP-koden omvandlar till exempelvis sekunder eller Hz. Audio, modulerade signaler och intern aritmetik får gå utanför intervallet. Velocity följer den separata regeln i §2.

Använd [float 0, 1] för kontinuerliga reglage som ska nå exakt 1,0.

#### Förhandslyssning och redigering

Behåll befintliga `param namn = värde;` utan intervall som float tills de migreras. Nya deklarationer har en icke-tom etikett och ett intervall eller en lista med minst ett icke-tomt alternativ. Utan startvärde väljs noll om möjligt, annars lägsta värdet. Avvisa omvända intervall, bråktal för heltalsreglage och startvärden utanför intervallet. För `nparam` används [0, M] eller [−M, M] med ändligt M > 0. Dividera visningsvärdet med M, multiplicera med 128, avrunda till närmaste heltal (halvsteg från noll) och begränsa till tillåtet råintervall. Övre ändläget ger därmed 127/128.

Visa etikett och valt alternativ eller värde i editorns enheter. Reglagen saknar kabelport. Projekt och motorernas reglage-API använder DSP-värdet, inklusive normalisering. Vid ändring avrundas till närmaste steg enligt ovan och begränsas till intervallet. Båda motorerna ska ge samma värden vid start och vid ändring under spelning.

### NASM-data för en låt

Första steget skriver en fristående NASM-fil med konstanter, `.data` och `.bss` för Win32. Filen innehåller även spelaren nedan. Beräkna plats för skalärer och arrayer per sektion så att instrument inte reserverar FX-patcharnas delayminne. Blockanalysen använder högst 512 MiB för röstdata under provrenderingen. F6 ska tåla att Windows levererar tangentuppsläpp medan dialogen är öppen. Avbryt ska lämna låten orörd och nästa F6 ska kunna exportera igen utan att användaren behöver återställa fokus. Visa en klickbar knapp med både F6 och Export till höger i den gemensamma verktygsraden enligt §25, även vid minsta fönsterbredd och i routingvyn. Knappen och F6 öppnar samma exportdialog enligt §21.1. Exportera via F6 i trackern eller `--export-asm låt.json song.asm`. Med `--export-demo song.asm` exporteras ett inbyggt exempel med en ton enligt §31. Exporten ska vara deterministisk och bara inkludera refererade patchar. Redovisa använda opcodes utifrån instruktioner, aldrig operandbyte. Bevara gemensam slumpföljd över alla patchar. Lagra initialvärden, typer, arraylängder och markerade aout där de behövs.

Beräkna sektionernas basadresser, röststorlekar och arrayoffset vid export. Eliminera patch_metadata, section_metadata och typ- och initialvärdesmaskerna i Win32-spelaren. Använd typade laddningar för float och heltal i genererade rutiner. Arraybeskrivningar anger start i röstord, längd och typ. Nollställ arbetsminnet vid varje rendering och generera endast initiering av bitmönster skilda från noll, inklusive negativ flyttalsnolla. Initiera samtliga röster och FX. Utan sådana värden behövs ingen särskild initieringskod. Lägg ACTIVE med valda aout-index sist före END när minst en aout är vald. Beräkna OR av deras slutvärden enligt §7. Utan ACTIVE används gate. Behåll separata instanstillstånd även när bytekod delas.

Prova alla blocklängder som delar projektets patternlängd. Minimera antal byte för sekvenser och pooler, vid lika storlek välj längsta blocket. Numrera Notes före Notes + velocity. Referenser använder minsta möjliga av 1, 2 eller 4 byte. Lagra fulla celler som not följd av velocity. Utelämna velocity om inga instrument läser den.

Analysera en genomspelning med 16 platser och verifiera lägre gemensam kapacitet genom ny rendering. Välj tillräcklig kapacitet för round-robin enligt §3 och rapportera överskrivning vid 16. Kör tracks och FX i samma ordning som vid uppspelning med fast slumpfrö. Exportera lane-index i körordning och markera fördröjda skick separat. Kontrollera med NASM i Win32-format.

### Storleksoptimering av Win32-exporten

Specialisera sekvensering och rösthantering efter låten. Tracks helt utan Note får utelämnas vid export när ljud, timing, slumpföljd och FX bevaras. Behåll fungerande uppspelning även när alla tracks är tysta. Begränsa adressberäkningar för nodernas arbetsminne genom gemensam bas och fasta relativa adresser där det går. Bevara separata tillstånd per röst, arraygränser och återkoppling. Förenkla DSP i standard-ADSR och Delay/Reverb med bibehållna reglage och ljud. Förkorta jämförelser och logik med bibehållen NaN-hantering. Ta endast bort float32-avrundningar som kan visas överflödiga. En enskild provrendering räcker inte för att generalisera. Kontrollera bitidentiskt demoljud och jämför packad EXE med samma waveOut-värd.

### Valfri utökad x87-precision

Använd Float32 enligt §37.8. I experimentella Extended-kandidater kan temporära resultat stanna i x87-registren tills de lagras. Behåll avrundningsläget till närmaste, heltalsregler och 32-bitars lagring. Avvikelser i ljud, fas, villkor och återkoppling är möjliga. För demon ska även detta läge ge ändliga samples och RMS-avvikelse under 0,001 mot ordinarie export. Kontrollera alla tre strategierna.

### Packningsvänlig x87-kod

Skriv ut aritmetik, min/max, logik och arrayåtkomst direkt i nodrutinerna utan separata calc-anrop. Utför nödvändig float32-avrundning direkt via fstp och fld i nodkoden om inte en lagring redan avrundar. Behåll den gemensamma nodrutinen mellan instanser. Mät packad storlek med samma startobjekt och Crinkler-inställningar samt kontrollera ljudet bit för bit mot tidigare export.

### Fristående song.exe

Bygg en fristående Win32-fil med samma basnamn bredvid exporterad NASM via `./tools/build-song.ps1 target/song.asm`. Lämna källfilen oförändrad. En separat uppspelningsdel anropar _synthen_render en gång och spelar hela stereobufferten via WinMM med låtens samplingsfrekvens. Vänta tills ljudet spelats klart, avsluta utan loop eller konsolfönster och returnera felkod vid ljudfel. Körning kräver varken projektfiler, NASM eller Rust. Misslyckad assemblering eller länkning ska lämna eventuell tidigare exe intakt.

### Win32-spelare med x87

Generera bara använda fasfunktioner. afract ska utnyttja qword-konvertering och befintligt arbetsminne utan extra x87-stackdjup.

Snabb ASM via F6 och båda exportkommandona ska generera en NASM-fil som kan assembleras med `nasm -f win32` och länkas utan Rust eller externa bibliotek. Den exponerar `_synthen_render` med 32-bitars cdecl-signatur `void synthen_render(float *stereo)`. Anroparen reserverar SONG_SAMPLES * 2 float. Skriv ett varv av låten från rad noll som sammanflätad vänster och höger utan klippning. Ingen ljuddrivrutin i spelaren. Varje anrop återställer röster, minne, återkoppling och slumpfrö. Spelaren har gemensamt arbetsminne och anropas seriellt. Bevara anroparens x87-miljö och callee-saved register.

Använd en nodinterpreter med x87 för flyttal, 32-bitars heltal enligt §6 och kod endast för använda opcodes. Initiera tillstånd och normaliserade värden, kör sekvenserna enligt §2, röster enligt §3 och FX inklusive Master enligt §4. Spela även effekter på tysta rader. Använd samma gemensamma slumpföljd som Rust. Kontrollera monterad och länkad spelare mot Rust-stackspelaren på enkla signaler, rader, stereoeffekter, upprepade renderingar och den medföljande demon. Enkla exakt representerbara värden ska stämma exakt. Transcendentala funktioner kan ge avrundningsskillnader som ska mätas och redovisas. För medföljande demo krävs ändliga värden och RMS-fel under 0,001 över hela stereobufferten.

### Gemensam patchström och sektioner

Exportören genererar spelare och data tillsammans. Samma interpreter kör instrument och effekter ur en gemensam pool med variabellånga patchar. Varje sektion lagrar två referenser.

- **Patch** är en direkt byteoffset från `patches_data` till första instruktionen. Flera sektioner kan ha samma offset.
- **Destination** identifierar en mottagande lane och därmed dess stereoackumulatorer. Master har fysisk utgång. En patchoffset ensam identifierar inte en lane.

Lägg tracks först, sedan lanes i beräknad körordning med master sist. Följ §4 för fördröjda återkopplingskanter. De första `NUM_TRACKS` sektionerna får vardera `MAX_VOICES` platser. Därefter får varje lane en permanent voice. Antalet voices behöver inte lagras per sektion.

Generera konstanter för SAMPLE_RATE, BEATS_PER_MINUTE, ROWS_PER_BEAT, NUM_TRACKS, MAX_VOICES, NUM_NOTE_PATTERNS, NUM_FULL_PATTERNS, NUM_PATCHES och NUM_LANES. Utelämna oanvända delar enligt §2.

Följande NASM-skiss visar layouten. Den visar två tracks, en effekt och master. Effekten och master delar här en enkel genomgångspatch. Lane-index 1 och 0 avser mottagarnas buffertar. Sista sektionens destinationsfält används inte. Etiketter och opcodes är symboliska.

~~~asm
section .data
sections:
    dw bass - patches_data, 1
    dw bass - patches_data, 0
    dw pass - patches_data, 0
    dw pass - patches_data, 0
sequences:
    ; per track
note_pattern_pool:
full_pattern_pool:
patches_data:
bass: db OSC, 0, 12, ENV, 0, 12, 96, 32, MUL, OUT, 2, END
pass: db PUSH_LEFT, OUT, 0, PUSH_RIGHT, OUT, 1, END
patches_end:

section .bss
normalized:  resd patches_end - patches_data
lane_inputs: resd NUM_LANES * 2
voice_data:  resd (NUM_TRACKS * MAX_VOICES + NUM_LANES) * VOICE_SIZE
~~~

I skissen räknas VOICE_SIZE i 32-bitarsord. Exportören väljer fältbredd efter största nödvändiga referens, exempelvis db eller dw. Kontrollera vid export att alla referenser ryms och pekar rätt. Spelaren behöver ingen separat `patch_offsets`-tabell eller sökning efter patchgränser. Varje opcode förbrukar sina operander. Bara i instruktionsposition avslutar `END` aktuell patch.

För basvarianterna gäller följande regler. Se §15 för en extra kandidat som även använder tabellen för konstanter. Räkna läsställen för normaliserade byteoperander i den färdiga nodkoden, oberoende av antal instanser. Utan läsställen utelämnas buffert, skalfaktor och initieringsloop. Vid ett enda läsställe läses byten signerad och multipliceras med 1/128 direkt, utan buffert eller initieringsloop. Flera läsställen delar följande tabell.

Vid initiering beräknas `normalized[i] = (int8_t)patches_data[i] / 128.0` för varje byte, inklusive opcodes. Floatkopian tolkar varje byte som signerad. Rådatan förblir oförändrad. Exempelvis ger `0x80` värdet −1,0 i tabellen. Samma index läser råbyte eller motsvarande float. I basvarianterna använder bara normaliserade parametrar floatkopian. Inga patchgränser behöver tolkas i initieringsloopen.

### Konstantvikning och eliminering av död kod vid export

Ersätt okopplad `modin` med konstant noll. Eliminera oanvänt djup och oanvänd kabelberäkning. Vid fast djup noll får multiplikationen och dess källberäkningar utgå när det är säkert enligt reglerna för bieffekter och flyttal nedan. Använd stacken för multiplikationen utan extra nod eller minnesplats per voice när stackdjupet tillåter det.

Specialisera efter de värden som är konstanta under hela låten. Vik konstanta uttryck, välj kända grenar och ta bort oanvända beräkningar och parameterdata. Om alla oscillatorer har samma fasta sinusval behövs varken väljartest, övriga vågformer eller lagrat val. Om fasoffset alltid är noll ska dess parameter och överflödiga beräkningar försvinna. Behåll dynamiska val där de kan ändras. Dela bara specialiserad kod mellan kompatibla instanser.

Identiska parametervärden inom en delad rutin ska inte kräva instansoperander. Ta även bort neutral aritmetik som multiplikation och division med konstant ett. Bevara dynamiska reglage, typkonverteringar, slumpanrop och tecknet på noll. Förenkla inte generell flyttalsaddition med positiv noll eftersom −0 + 0 blir +0.

Bevara observerbara resultat, tillstånd, trigger och slumpföljd. Ett slumputtag får försvinna om inget observerbart resultat påverkas, exempelvis när alla spelarens återstående slumputtag multipliceras med konstant noll för phaseadd. Behåll uttaget om tecknet på noll kan observeras, exempelvis i en division. Beakta tecken på noll, NaN och oändligheter. Ändra inte editorns möjlighet att justera reglage under uppspelning. Första verifieringen använder stackspelarens fristående noder med fasta reglage. Jämför ljud och kodstorlek mot motsvarande handskrivna specialisering.

För en fast patchgraf ska exporten använda designerns aktuella reglagevärden med samma kvantisering som vid liveuppspelning. Fasta reglage saknar skrivbara platser. Behåll kopplade signaler, modulationsdjup, återkoppling och markerade `aout`. Ta bort oanvända utgångar och rena noder som saknar väg till ljud eller röstlivslängd. Bevara ordningen för gemensamma slumputtag. Jämför startpatchens ljud, röstlivslängd, bytekod och röstminne med den redigerbara grafen i `--probe`.

Vid export av fasta grafer ska konstanta signaler kunna följas genom flera noder. En utgång vars sista skrivning är ovillkorlig och konstant efter grenval kan ersätta en framåtriktad kabel i körordningen. Om alla källor är konstanta ska summan beräknas i samma ordning som vid uppspelning, med första värdet som start. Applicera `modin`-djup efter summeringen. Behåll dynamiska summor, villkorliga skrivningar och läsningar av föregående sample. Verifiera mot handskriven specialisering och livegraf, inklusive första samplet vid återkoppling.

Vid export får ren vidarekoppling genom Stereo In och Audio Output ersättas med direkt läsning och skrivning enligt §4. Utgå från nodernas faktiska DSP-kod så att redigeringar, kanalmappning, summering och återkoppling bevaras.

Ta bort oanvända lokala beräkningar, även när de skriver till egna variabler eller arrayer som ingen utgång eller bieffekt använder. De ska inte kräva röstminne. Prioritera dessa förenklingar före senare storleksoptimering med Crinkler.

**Framtida idé** Egna `static`-noder skulle kunna dela globalt tillstånd inom spelaren och generera assembler direkt. Syntax och livscykel är öppna.

### Jämförelse av packade nodrutiner

Snabb ASM via F6 och --export-asm behåller specialiserad export. För jämförelse skapar `--export-variants SONG.json DIR` fyra ordinarie NASM-filer och vid ändrad compact-layout även compact-original.asm enligt §13 från samma projekt och samma röstanalys. Compact enligt §12 utgår från specialized. Alla fyra varianter använder högst en opcode per nodtyp. Inom typen kan en instansoperand välja intern kodväg. Mellan olika typer utan parametrar kan shared.asm även dela opcode och hybrid.asm dela delrutiner där specialized.asm behåller separata kodvägar. Utgå från typad stack-IR efter konstantvikning. Ingen hårdkodning av nodnamn eller oscillatorer. Dela endast kod där kontrollflöde, x87-stack, operander och lagring är kompatibla. Behåll specialisering när ett säkert gemensamt avsnitt saknas. Varianterna ska ge bitidentiska stereoramar, inklusive vid återkoppling och slumpanrop.

`./tools/pack-song.ps1 -Song SONG.json -Output target/song.exe -Crinkler PATH` bygger alla tillgängliga kandidater med samma uppspelningskod, verktyg och inställningar. Visa packade storlekar och vald strategi. Välj minsta exe, vid lika storlek i ordningen specialized, shared, hybrid, compact, compact-original. Spara vinnande exe och motsvarande Synthen-källa med samma basnamn. Kör inte spelarna. Lämna befintliga resultat orörda vid misslyckad export eller provlänkning. Återställ den tidigare ASM-filen om en låst exe hindrar bytet.

### Återanvändning av DSP-kod

Identifiera identiska nodimplementationer i normaliserad IR. Kommentarer och lokala namn ska inte hindra delning. Bevara typer, konstanter, portordning, tillståndslayout och bieffekter. Dela den genererade rutinen medan parametrar, kablar och röstminne tillhör respektive instans.

Gruppera alla exporterade instanser enligt §5 före specialisering. Använd en enda opcode för varje kvarvarande nodtyp även vid olika reglage, kabeldragning och kodvägar. Gemensamma parametervärden inom typen ska vara konstanter utan instansoperand eller parameterläsning. Ta bort grenar som då aldrig kan köras. Om alla Osc väljer Saw ska sinuskoden försvinna. Vid sustain 1 i standard-ADSR behövs inte decay-beräkningen. Generera x87-rutiner från kompilatorns stack-IR. Patchströmmen innehåller nodopcodes, varierande operander, eventuell routing och ACTIVE samt END. Den innehåller inga interna aritmetikinstruktioner eller hopp från nodernas DSP-kod. Identiska specialiseringar delar rutin även över patchgränser. Baka in gemensamma konstanter och bindningar. Låt variationer med samma instruktionsstruktur och typer använda instansoperander. Konstantvikning kan ge skilda specialiseringar när kodvägar eller typer skiljer sig. Behåll separata tillstånd och samma ordning för slumpanrop. En opcode är en byte, med en utökad kod för stora låtar.

Låt x87-stacken leva mellan nodanrop. För direkta engångskopplingar med kompatibel stackordning, till exempel OSC → ADSR → MUL, ska mellanvärden kunna stanna på stacken utan STORE och LOAD. Bevara float32-avrundning och högst åtta x87-värden. Behåll röstminne vid återkoppling, delade läsningar, för högt stackdjup och osäkra flöden. Jämför hela spelaren mot Rust och mät storlek före packning.

### Utvecklingsordning

1. Rust-baserad referens-VM.
2. Kompakt stackbaserad bytecode.
3. Generera en specialiserad assemblerinterpreter för Windows x86, 32 bitar, x87.
4. Generera även direkt assembler från samma plattformsoberoende IR. Andra målplattformar kan tillkomma senare.
5. Jämför packad totalstorlek, ljudavvikelse, CPU och minne.

Med -Crinkler ska build-song.ps1 assemblera låten och WinMM-värden med NASM och länka direkt med Crinkler för Win32 utan nätverksåtkomst. Använd /SUBSYSTEM:WINDOWS, /COMPMODE:INSTANT, /HASHTRIES:1 och /HASHSIZE:4 genom hela sökningen. Kontrollera SAMPLE_RATE och SONG_SAMPLES. Bygget ska inte starta spelaren. Vid länkfel eller utebliven eller tom EXE ska tidigare utdata bevaras.

**Teknikförslag:** Rust för editor, graf, kompilator och referensmotor. Utvärdera egui med egen grafyta, cpal och midir. Håll DSP-kärnan oberoende av editorn.

## 8. Verifieringsfall för första prototypen

- Kontrollera att `in` avvisar startvärden och reglageändringar, summerar kablar och ger noll utan kabel i båda motorerna.

- Verifiera `modin` i båda motorerna. Med grundvärde 0,5 och additiv modulation ska en okopplad port ge resultatet 0,5. Anslut 0,75 och −0,25 till samma port. Djup 0,5 ska ge 0,75. Ändra djupet till −0,5 under spelning och kontrollera att resultatet blir 0,25. Koppla loss båda kablarna och verifiera att resultatet återgår till 0,5 medan reglaget står kvar på −0,5.

- Koppla Stereo In till Audio Output i en lane. Mata in vänster 0,25 och höger −0,5. Direktkoppling ska ge samma värden och korsade kablar ska ge vänster −0,5 och höger 0,25. Byt ordning på utgångsdeklarationerna, spara och öppna igen. Kanalernas kopplingar ska vara oförändrade.

| Test | Förväntat resultat |
|---|---|
| Två tracks delar patch men har olika destinationer | `OUT 2` går till rätt lane för varje track. Fas och envelopes är oberoende. |
| C-4, tom rad, E-4, OFF med lediga voices | Tom rad håller C-4. Vid E-4 ser gamla och nya voicen varsin trigger på samma sample med motsatt gate. OFF släpper bara E-4. |
| Två kodnoder läser gtin | Båda ser samma puls under exakt ett sample. |
| Release efter OFF | Voicen körs tills dess active out slocknar. En delay-lane fortsätter därefter. |
| Hållen not följd av ett helt tomt pattern | Gate förblir hög utan ny trigger genom hela det tomma patternet. |
| Lane med tyst ingång och aout = 0 varje sample | Patchen körs varje sample med active och gate satta till true vid start. DSP-state bevaras. |
| Velocity 0, 1, 127, 128 och OFF | 0 och 128 på noter ger full styrka. OFF startar aldrig en not. |
| Export med vardera poolen ensam och båda ihop | Samma noter och styrkor vid uppspelning. Oanvänd avkodning saknas. |
| Två sends till samma kanal, sedan två lanes i serie | Bidragen summeras och når master samma sample utan extra fördröjning mellan lanes. |
| `OUT 0`, `OUT 1`, `OUT 2` med värdena 1, 2, 4 | Mottagaren får 5 till vänster och 6 till höger. |
| Två lanes med samma patchoffset | Separat stereoingång och minne. En impuls i den ena påverkar inte den andra utan koppling. |
| Olika långa patchar med en operand som har samma bytevärde som END | Nästa patch nås direkt via sin startoffset. Operanden bryter inte körningen. |
| Två kopior från biblioteket | Ändrad kod i den ena lämnar den andra och mallen oförändrade. Identiska implementationer får dela exporterad kod utan att dela state. |
| Parameterbyte 0, 64 och 127 | DSP får 0, 0,5 och 0,9921875. Notvelocity 00 ger fortfarande 1. |
| Samma DSP som graf och kodnod | Jämför resultat sample för sample i referensmotorn och därefter med exporterad spelare vid samma parameterprecision. |
| Samma 64-radersprojekt exporterat med block om 8, 16, 32 och 64 rader | Alla varianter ger samma noter, velocity, OFF och triggertidpunkter, även för noter som hålls över blockgränser. |
| Återkoppling i graf och mellan lanes | Varje återkopplingskant levererar föregående sample även efter omnumrering. |

### Verifiering av gränssnittet

- Med line jump 1 och hög nibble markerad, skriv `4 5 6 7` över `0A 0B 0C 0D`. Kontrollera resultatet `4A 5B 6C 7D` och att markören åter står på hög nibble.
- Skriv hög nibble `8` på `70`. Kontrollera att editorn visar `80` och sparar `00`, att note-on får velocity 128 och att blocket kan ligga i Notes om övriga noter har full styrka. På `7F` ska samma tangent lämna värde och markör oförändrade.

- Duplicera en sekvensposition och gör kopian unik. Kontrollera efter sparning och öppning att namn, färger och patternreferenser bevaras och att kopian går att ändra separat.
- Infoga två kopior av en sparad nod. Ändra värdet i den första och kontrollera att den andra behåller sitt värde. Öppna patchen igen utan originalfilen.
- Öppna en äldre patch med grupper och paneler. Kontrollera att alla noder visas direkt i Patch, att kablar och ljud bevaras och att grafen går att spara och öppna igen.

## 9. Återstående trackerbeslut

- Hur påverkar start, stopp, loopning och sökning voices och effektminne?

## 10. Planerad ljuddesign och fysisk modellering

Detta avsnitt beskriver inriktningen för ljuddesign. Beslutade beteenden i §3–7 gäller för befintliga projekt. Förslag och öppna frågor behöver beslut innan de låses i tester.

### Gemensam Osc och LFO

Använd samma oscillator för ljud och modulation. Välj frekvensläge oberoende av hur tillståndet delas.

| Läge | Frekvens |
|---|---|
| Note | Följ noten med ratio, halvtoner och cents enligt §5. Kräver Voice. |
| Hz | Ange en frekvens oberoende av noten, exempelvis 0,25 Hz för vibrato eller 440 Hz för en ton. |
| Sync | Ange period i slag eller notvärden. En period per slag vid 120 BPM ger 2 Hz. |

Vågformer och modulation följer §5. Förslag för senare utökning är Half Sine och Rectified Sine. Bibliotekssökning efter LFO ska hitta den gemensamma oscillatorn.

Beslutade detaljer för oscillatorn och bakåtkompatibilitet finns i §5. Delat tillstånd är ett separat steg.

### Voice och Global

Scope är en nodegenskap. Visa den på noden och låt den ändras utan att ta en DSP-ingång. Voice är standard för befintliga instrumentnoder. Varje röst har eget tillstånd. Global delar ett tillstånd inom en instrumentinstans. Två tracks som delar patch har fortfarande separata instanser. En FX-lane har redan eget tillstånd enligt §4.

Kör den globala delen av grafen en gång per sample före instansens röster, även under tysta rader utan aktiva röster medan motorn kör. Alla röster läser samma resultat. Nya noter startar inte om den globala fasen. Exempel är gemensamt vibrato, tremolo, slumpmodulation och stegad styrning.

Tillåt Global → Global, Global → Voice och Voice → Voice. Avvisa direkta Voice → Global-kablar och globala beroenden av enskilda rösters note, velocity, gate eller trigger. Ange berörd nod och orsak. Kontrollera aktiva beroenden efter lägesval så att en Osc i Hz eller Sync kan vara global. En uttrycklig läsning av föregående spårsumma enligt nedan är skild från en direkt kabel.

Shift + högerklick på nodrubriken växlar Voice och spårlokal Global. Visa enbart märket G på spårlokala globala noder. Spara valet per instans i nod, patch och låt. Visa Global även i kompakta lägen. Äldre filer utan val öppnas som Voice. Ändra inte andra instanser av samma nodtyp. En avvisad ändring ska bevara den tidigare grafen och dess ljud.

Globala noder lämnar styrsignaler via `out`. För denna version avvisas deklarationer av `audioin`, `audioout`, `aout`, `nin`, `vin` och `gtin` i global egen kod. Koppla signalen till en Voice-nod för ljudutgång. Fabriks-Osc i Hz eller Sync använder en enda intern startpuls vid instansens första sample för startfas och S&H. Mode växlar då mellan Hz och Sync. Återgå till Voice för att välja Note.

Spår, fristående provspelning och varje FX-lane har oberoende tillstånd. Ny uppspelning eller ersatt graf börjar med nytt globalt tillstånd. Behåll tillståndet vid loop, reglageändring och notsläpp. Global får inte i sig aktivera en röst. Vid tystnad fortsätter klockan för en instans så länge den renderas. En fristående röst utan pool är en egen instans.

Utvärdera globala noder i grafens beroendeordning före Voice, med samma regler för en samplings återkoppling inom respektive delgraf som i §5. En kabel från Global till Voice levererar aktuellt sample oavsett nodindex. Slumpanrop följer körordningen i §6. Förbered minne och körordning innan realtidsrendering. Verifiera med olika starttider, tysta mellanrum och återanvända röster i VM, stackspelare och Win32-export.

### Audio Input och föregående utgång

Använd redan renderat ljud som insignal i instrument och FX. Bevara dagens `audioin` för aktuell lane enligt §4. Library har separata redigerbara mallar Last Voice, Last Track och Last FX med utgångar left och right. DSP-deklarationerna är `lastvoice l,r;`, `lasttrack l,r;` och `lastfx l,r;`. Med föregående menas exakt ett stereosample tillbaka, även över en ljudblocksgräns.

| Källa | Signal vid sample n |
|---|---|
| Current Input | Befintlig summerad lane-ingång vid n. Tyst i ett fristående instrument. |
| Last Voice | Den egna röstens summerade ljudutgång vid n−1, före spårsummering. Endast Voice. |
| Last Track | Det egna spårets summa av röster vid n−1, före FX. Samma värde för alla läsare på spåret. |
| Last FX | Vald lanes färdiga stereoutgång vid n−1 efter dess patch, före vidare sändning. Även egen lane och Master kan väljas. |

Alla läsare ser samma frysta föregående värde för en given källa under hela samplet. Publicera nya värden först när samplet är färdigrenderat. Börja med noll i båda kanalerna. En tyst källa ger noll vid nästa läsning. Blanda aldrig in en annan röst bara för att den kördes sist. Läsningen förbrukar inget ljud, ändrar ingen destination och inför ingen extra fördröjning i befintliga sends eller cykelkanter. En lane kan alltså gå till Master och samtidigt mata tillbaka ljud till ett instrument.

Last FX är en gemensam ingång per sektion (track eller lane inklusive Master) som kopplas separat i routingvyn. Håll lane-ID:n utanför patchen enligt §4. Spara bindningen i låten, bevara den vid omnumrering och visa saknad eller borttagen källa som frånkopplad med tyst signal. Äldre låtar saknar bindningar. Last Track och Last FX får användas globalt. En FX-lane har inget eget instrumentspår och läser noll för Last Track. Last Voice avser den lokala DSP-instansen, även i en FX-lane.

Behåll röstens historik under release, nollställ den vid nytt anslag även på återanvänd röst. Ny uppspelning börjar utan historik. F12 rensar återkopplingen. Provspelning använder valt spårs FX-bindning och egen instrumentsumma. Utan routing är Last FX tyst. Begränsa varje historikläsning per kanal till ±1 och ersätt icke-ändliga värden med noll utan att ändra ordinarie sends. En gemensam retur som mixas in i varje röst kan förstärkas med antalet röster. Prova både en och flera samtidiga röster och skilj avsiktlig excitation per sträng från en retur som ska summeras en enda gång.

### Exempel på fysisk modellering

En kort bruspuls exciterar en sträng. Blanda in Last Voice via dämpning och ett lågpassfilter. En stämbar fördröjning bestämmer strängens tonhöjd. Räkna in återläsningens enda sample och filtrets fasfördröjning i slingans totala fördröjning. Enbart Last Voice ger ingen stämbar sträng.

Skicka flera strängar till en gemensam FX-lane med resonansfilter som modellerar instrumentkroppen. Skicka kroppen vidare till Master och blanda försiktigt tillbaka Last FX i strängarna. Då kan en klingande sträng påverka andra aktiva strängar. Förslag för senare utredning är hur en vilande sträng kan börja resonera utan ett nytt notanslag.

### Distortion och digitala effekter

Sex redigerbara fabriksnoder finns i Library via sökning eller bläddring. Alla elva tidigare snabbval ska vara åtkomliga i nodbiblioteket enligt §26. Noderna använder vanliga signalportar `l` och `r` med utgångar `left` och `right`. Kanalerna behandlas oberoende med gemensamma reglage. En okopplad port läser noll. För mono räcker l → left. Koppla Stereo In och Audio Output för stereo i en FX-lane. Spara kod, portordning, reglage och kablar enligt §5.

Alla reglage nedan är heltal utom modulationsdjup enligt §6. Mix 0–100 % (standard 100) ger torr signal vid 0, bearbetad vid 100 och linjär blandning däremellan. Även vid Mix 0 fortsätter tidsberoende tillstånd. Alla minnen börjar på noll. DC Blocker saknar Mix. Modulationsingångar börjar med djup noll.

| Nod | Reglage efter l och r, i ordning |
|---|---|
| Distortion | Mode (Hard Clip, Soft Clip, Asymmetric, Foldback, Rectify), Drive 1–32 (4), Level 0–100 % (50), Mix, Drive Mod |
| Bit Reducer | Bits 2–16 (8), Mix, Bits Mod |
| Decimator | Rate Hz 1–65535 (12000), Mix, Rate Mod |
| Wavefolder | Drive 1–32 (3), Bias −100…100 % (0), Mix, Drive Mod |
| Saturator | Drive 1–32 (2), Warmth 0–100 % (50), Mix, Drive Mod |
| DC Blocker | Cutoff Hz 1–200 (20) |

För en insignal x, sätt z = x gånger Drive gånger exp2 av Drive Mod begränsad till ±4 oktaver. Utan modulation är z = x gånger Drive. Definiera clip(z) som begränsning till ±1, soft(z) som z / (1 + abs(z)) och fold(z) som 1 − abs(4 × fract((z + 1) / 4) − 2).

- Distortion startar i Hard Clip. I menyordning ger lägena clip(z), soft(z), soft(z) för positiva värden och soft(z × 0,5) för negativa, fold(z) samt abs(clip(z)). Skala enbart bearbetad signal med Level före Mix.
- Bit Reducer avrundar Bits + 8 × Bits Mod till närmaste heltal med halva steg uppåt och begränsar till 2–16. För s = 2 upphöjt till (bitdjup − 1), begränsa floor(x × s + 0,5) till [−s, s−1] och dividera med s. Två bitar ger nivåerna −1, −0,5, 0 och 0,5.
- Decimator samplar båda kanalerna samtidigt och håller senaste paret. När räknaren är ≤ 0, fånga aktuellt par och addera SR. Dra därefter varje sample av Rate Hz gånger exp2 av Rate Mod begränsad till ±4 oktaver, högst SR. Vid 48 kHz och 12 kHz fångas sample 0, 4, 8 osv. Bevara rest vid ojämna förhållanden.
- Wavefolder ger fold(z + Bias / 100). Saturator blandar linjärt mellan soft(z) vid Warmth 0 och en mjuk kubisk kurva vid Warmth 100. Med u = clip(z) är den kubiska kurvan u × (1,5 − 0,5 × u²).
- DC Blocker ger y = x − föregående x + exp2(−9,06472028 × Cutoff Hz × DT) × föregående y. Verifiera avklingning för en konstant insignal och separata kanalminnen.

Verifiera samtliga lägen mot beräknade värden, Mix, modulation, oberoende kanaler och minne i VM och stackspelare. Jämför Win32-rendering med referensen. Utelämna oanvända lägen vid fast export enligt §7.

### Verktyg, ljudkällor och modulation

Alla 24 noder finns sökbara i Library med redigerbar DSP och sparas enligt §5. Behåll tillgång till noderna enligt §26. Om inget annat anges används mono med utgång value, vanliga signalportar, heltalsreglage, nollställt minne och skalning i procent genom division med 100. Verifiera med kända signaler i VM och stackspelare samt representativa Win32-exporter.

- Constant ger Value i procent (−100…100, 0). Mixer summerar a, b, c, d med var sin nivå 0…100 % (100). Pan fördelar x linjärt till left och right med Pan −100…100 (0), från enbart vänster via halva nivån per kanal till enbart höger. Stereo Width ger left och right från l och r genom att behålla mittsignalen och skala sidosignalen med Width 0…200 % (100). Crossfade blandar a till b linjärt med Mix 0…100 % (50).
- Clamp begränsar x mellan Low och High i procent (båda −100…100, standard −100 och 100, sortera gränserna). Abs och Invert ger absolutvärde respektive −x. Min och Max väljer minsta respektive största av a och b. Note ger rått notnummer enligt §6, Velocity ger vin, Gate ger 0 eller 1 samt separat utgång pulse för trigger.
- White Noise ger random() en gång per sample. Pink Noise approximerar rosa brus med tre parallella lågpass på samma slumpvärde, med poler 0,998, 0,96 och 0,6 och en direktväg. Vikta normaliserade lågpass med 0,78, 0,16 och 0,045 och direktvägen med 0,015. Brown Noise ger föregående värde gånger 0,995 plus 0,05 gånger random(), begränsat till ±1.
- FM Operator och Supersaw följer notfrekvensen enligt Osc, nollställer heltalsfas vid gate och trigger och avancerar före avläsning. FM Operator ger sinus med Ratio 1…16 (1) och fasmodulation från signalen fm gånger Index 0…16 (1) i varv. Supersaw ger medelvärdet av tre sågtänder vid −Spread, 0 och +Spread cent (0…100, 12).
- Karplus-Strong använder en ring per röst. Vid gate och trigger startar en ny period med brus, ett random() per sample under första perioden. Periodlängden är SR / notfrekvens avrundad till närmaste heltal och begränsad till 2…4096 sample vid anslag. Därefter ersätts varje värde med medelvärdet av det och nästa värde i ringen gånger Feedback 0…100 % (98). Ge ut det nya värdet. Tyst före första anslaget. Använd separat amplitudenvelope för ljudkällorna.
- AD, Decay och Pitch Envelope startar om vid gate och trigger och fortsätter efter gate-off. Decay ms 1…5000 (200), för AD även Attack ms 1…5000 (10). Avrunda varje tid i sample till närmaste heltal, minst ett. AD stiger linjärt från 1/N till 1 under attacken. Decay och Pitch Envelope börjar direkt vid 1. Efter toppen faller alla linjärt till 0 på angiven decaytid. AD och Decay håller rösten aktiv medan envelopen är positiv via aout. Pitch Envelope multiplicerar med Amount −48…48 (12) halvtoner och dividerar med 12 för modulation i oktaver utan att styra röstlängd.
- Sample & Hold fångar x när clock går från ≤0 till >0, annars behålls värdet. Slew begränsar ändring per sample mot x till ±1000 / (SR × Time ms), Time ms 1…5000 (50).

### Stereo, filter och dynamik

Sju sökbara redigerbara fabriksnoder i Library med samma stereokoppling och sparning som Distortion. Ingångar l och r, utgångar left och right. Separata kanalminnen från noll, gemensamma heltalsreglage. Bara dynamiknoderna länkar kanalerna genom gemensam förstärkning. Mix 0…100 % ger linjär blandning från torr till bearbetad signal med fortsatt intern bearbetning även vid noll. Siffror inom parentes anger standardvärden.

- Delay enligt §77 ger även chorus och flanger. Phaser utgår.
- Comb Filter har Time ms 1…100 (10), Feedback −95…95 % (50), Mix (50). Fast fördröjning avrundad till närmaste sample (halva uppåt), begränsad till 1…8192 sample. Läs före skrivning och skriv insignal plus återkopplad fördröjd signal gånger Feedback.
- EQ har Low, Mid och High i dB −24…24 (0). Dela med två parallella enpoliga lågpass vid 250 och 4000 Hz. Varje filter ger x + (föregående utgång − x) × exp2(−9,06472028 × Hz × DT). Banden är långsamt lågpass, snabbt minus långsamt samt x minus snabbt. Använd förstärkning exp2(dB / 6,0206). Summera som korrigeringar till originalet så att noll dB ger exakt originalsignal.
- Compressor har Threshold i procent av full nivå 1…100 (50), Ratio 1…20 (4), Attack ms 1…500 (10), Release ms 1…5000 (100) och Mix (100). För topp p = max(abs(l), abs(r)) över tröskeln t är målförstärkningen (t + (p − t) / Ratio) / p, annars 1. Ratio avser linjär amplitud. Utgå från förstärkning 1 och närma dig målet varje sample med andelen 1 − exp2(−1000 × DT / ms), Attack vid sänkning, annars Release.
- Limiter har Ceiling i procent 1…100 (95) och Release ms 1…5000 (100). Samma topp och initiala förstärkning. Mål 1 under taket, annars taket / p. Sänk omedelbart, återgå som Compressor. Begränsa slutvärdet till ±taket även vid avrundning. Ingen framförhållning.

Verifiera impulssvar, modulation, mix, stabil återkoppling, stereoseparation, länkad nivåreglering och återhämtning i VM och stackspelare. Jämför Win32 med Rust enligt §7.

### Bibliotekskategorier och fabriksbank

Gruppera biblioteket så att även nya noder går att hitta på minsta arbetsytan. Ge Library ett synligt kategorival för fabriksnoder med mus och tangentbord. Alla fabriksnoder ska nås, varje nod i en kategori. Kombinera med textsökning. Det ska gå att återgå till alla och nå Project, favoriter, senaste och egna noder utan kvarhängande kategorifilter. Bevara infogning enligt §5 och §26.

Historiskt verifieringsmaterial enligt §31 omfattar en fabriksbank i demos/factory med fristående redigerbara patchar enligt §5 som öppnas med Open. Visa ljudkällor och modulation i bas, lead, pad och plockad sträng, samt kick, virvel och hi-hat. Använd två stereoeffektpatchar med Stereo In och Audio Output enligt §4. Visa användningen i två egna kompletta låtar i olika stilar med flera patterns, återanvändning i sekvensen och FX-routing. Låtarna ska innehålla sina patchar och gå att öppna utan externa filer. Dokumentera hur man provar ljuden. Verifiera laddning, VM och stack, hörbar signal och ändliga stereovärden, samt Win32-export av låtarna utan toppar över full nivå.

### Kompilering och verifiering

För tidigare sparade LFO enligt §5 börjar fasen på noll. Vid varje sample uppdateras den först med `phase = fract(phase + rate * DT)` och sedan beräknas `value = sin(TAU * phase) * depth`.

Verifiera de medföljande låtarna från början till slut med referensspelaren och Win32 enligt §7. Mät toppnivå och RMS-fel över båda kanalerna. Kontrollera även att den ursprungliga demolåten behåller sitt ljud jämfört med Early Access 2. Mät packad storlek med samma värd, exportstrategi och verktyg för varje jämförelse.

Behåll samma sampleordning i förhandslyssning, referens-VM, stackspelare och Win32-export. Förbered minnet utanför ljudtråden. Dela historik per läst källa inom rätt instans. Utelämna oanvänd historik, globala körsteg och döda vågforms- och effektgrenar där §7 tillåter det. Bevara observerbara tillstånd och slumpanrop. Jämför faktisk Crinkler-packad storlek med och utan funktionerna.

- Öppna äldre Osc- och LFO-patchar och jämför kablar, inställningar och rendering. Jämför Square och Triangle vid kvartvarven med §6.
- Starta tre toner vid olika tidpunkter. Kontrollera identisk global modulation, fortsatt fas genom tystnad och separat tillstånd på ett annat spår. Kontrollera att en otillåten kabel avvisas innan en spelande graf ersätts.
- Mata en vänsterimpuls på sista samplet i ett block. Läs den på första samplet i nästa block, utan läckage till höger. Prova egen röst, spårsumma och lane i olika körordning.
- För en impuls med direkt utgång och retur via Last Voice med förstärkning 0,5 ska följden bli 1, 0,5, 0,25, 0,125. Kontrollera att två röster förblir oberoende och att Last Track ger deras summa.
- Kontrollera en FX-retur samtidigt med ordinarie väg till Master. Prova en delad patch med olika källor, sparning, återöppning, borttagning och omnumrering av lanes.

## 11 – Globala signaler

Historik. §36 ersätter denna routing och de delar av §12–§35 som förutsätter låtens Global-lanes eller deras signalportar.

F4 visar Global och FX. Ny Global kopplar en Osc i Hz till Global Output med namnet vibrato. Låten har en ordnad lista Global före spåren. Varje plats kör en separat patchinstans en gång per sample även i tystnad, med gate och velocity 1, trigger 0 och tyst audioin. Last FX kan väljas per plats och läser föregående sample. Vanlig audioout från Global går ingenstans. Instrument och FX behåller sin körordning. Äldre nodscope enligt §10 bevaras för kompatibilitet.

DSP deklarerar globalout namn; och globalin namn; som skalära signaler. Global Output publicerar efter sin lane, Global Input läser tidigare publicerade värden i samma sample. De första 256 olika publicerade namnen ryms, övriga ignoreras. Samma namn delas över hela låten, sista publiceringen vinner. Saknad signal ger noll. Endast Global publicerar. Namnen anges i nodens DSP. Ingen allokering i ljudloopen.

Verifiera två spår och FX med samma signal, ordning mellan Global-lanes, tystnad, saknad signal, sparning och borttagning samt överensstämmelse mellan förhandslyssning, stack och x87. Äldre låtar saknar Global-lista och ska fungera oförändrat.
## 12 – Exportoptimering

### Rösthantering per låt

Låtens Voice Management är på som standard även för äldre filer. Vid avstängt läge återanvänds en fast röst per spår för varje ny ton, med ny trigger och utan överlappande utklingning. OFF släpper rösten som vanligt. Samma beteende gäller uppspelning i tracker och patchvy, inklusive livebyte av patch, referensrendering och alla exportstrategier. Avsiktlig återanvändning ger ingen varning om stulen röst. Vid en röst per spår ska compact kunna utelämna röstloopen och tabellen över hållna röster. Fristående tangentbords- och MIDI-spel behåller sin polyfoni. Visa och växla läget i SETTINGS vid stopp. Spara valet i låten.

Verifiera överlappande noter, OFF, byte av instrument under spelning, sparning, äldre filer och att exporten använder exakt en röst per spår när läget är av.

### Separata inliningprov

Vid fördjupad packning ska varje internt direkt anropsmål i den exporterade låtspelaren undersökas separat, inklusive random, matematik, nodrutiner, VM, historik och sequencer. Använd samma precision, startkod och Crinkler-inställningar. Prova inlining per rutin från oförändrad bas och kombinera förbättringar stegvis. Behåll minsta uppmätta EXE med motsvarande byggbar ASM, välj ursprunglig vid lika storlek. Visa storlek per prov eller orsak när säker inlining saknas. Prova alla skilda basstrategier. Redovisa att sökningen inte är uttömmande. Externa Win32-anrop ligger utanför låtspelaren.

Bevara lokala etiketter, register, stackbalans, kontrollflöde, x87-avrundning och anropsordning. Testa bitidentiska stereoramar för individuella ingrepp och kombinationer. Vanlig packning ska kunna köras utan extra söktid. Ingen spelare ska startas av packningsskriptet.

### Kompakt export

Jämför en kompakt kandidat med befintliga specialized, shared och hybrid. Behåll de tre tidigare kandidaterna som referens och behåll befintlig enkel export. Vid packning väljs minsta faktiska EXE, tidigare kandidat vinner vid lika storlek. Samma inställningar för Crinkler, värd och precision gäller alla kandidater.

- Läs Global-signaler direkt från publicerarens lagring när varje användning av läsarpatchen har samma källa. Vid olika källor ska rätt värde levereras till varje instans i publiceringsordning enligt §11.
- Vik bevisat konstanta Global-signaler över patchgränser inklusive saknade signaler. Bevara flyttalsbitar, samplingsordning, tillstånd, sidoeffekter och slumpsekvens. Behåll vanlig läsning vid osäkerhet.
- Eliminera onödig x87-temporärlagring när precision och avrundning bevaras. Specialisera sequencerns initialisering för Global efter använda ingångar.
- Verifiera bitidentiska stereoramar mot ordinarie export vid samma precision, inklusive delade patchar, tystnad och återkoppling. Mät verkligt packad storlek för Shared Motion och äldre demo. En enskild kandidat får vara större.

## 13 – Tidig konstantvikning och färre röstplatser

I compact ska bevisat konstanta Global-ingångar kunna ersättas före grafens specialisering i Float32. En saknad signal är positiv noll. Kräv samma flyttalsbitar vid varje användning av läsarpatchen. Tillämpa kända värden även genom en kedja av Global-lanes, framåtriktade kablar och fasta modin-djup. Ta bort villkor med känt utfall och de beräkningar, temporärer, tillstånd och buffertar som därmed blir oanvända. Behåll publiceringsordningen, inklusive gränsen 256 namn. Ingen återkoppling får bli en framåtriktad konstant.

Utelämna röstplatser för Global-ingångar som ersatts helt av direktläsningar eller konstanter, även vid utökad precision. Bevara platser för dynamisk kopiering. Använd försiktig reservväg när beräkningsprecisionen inte kan säkerställas. Extended behåller tidigare avrundningsordning. Inget generellt antagande att en dynamisk signal gånger noll ger positiv noll. Bevara tecken på noll, aktiva röster, observerbart tillstånd, historik och ordning för slumpanrop. Specialiseringen får inte påverka direktspelet eller övriga exportkandidater.

Mindre röstminne kan ge större packad kod. Vid --export-variants i en ny eller tom katalog ska compact-original.asm också skapas när optimeringarna i §13 ändrar compact-källan. Det är §12 med tidigare lagring och sen ersättning av konstanter, med samma röstanalys. Jämför även denna variant vid packning och anropssökning. Publicera den minsta filen enligt §7. Snabb ASM via F6 och --export-asm behåller specialized.

Verifiera bitidentiska stereoramar mot specialized i båda precisionslägena. Prova flerledade signaler, modin, döda grenar med buffert och slump, ändrade publicerare, saknad signal, negativa nollor och återkoppling. Jämför VOICE_WORDS, genererad kod och faktisk packad EXE med samma inställningar före och efter på en låt med fast modulation samt en med dynamisk signal.

## 14 – DSP-patternmatchning och automatisk outlining

Utöka `--export-variants` med valfri `--outline` före eventuell `--extended`. Vanlig ASM-export och Snabb ASM via F6 ska ge oförändrad kod. Sök i den genererade instruktionsföljden för hela låtens DSP-noder, även mellan olika nodtyper. Begränsa sökningen deterministiskt. Dela enbart raka, icke överlappande block som upprepas och bedöms kunna spara kod. Korsa aldrig etiketter, hopp, anrop, makron eller andra osäkra instruktioner.

Skapa en kandidat för exakt upprepade block och en för block med olika adresser till röstminne eller konstanter. En adress får skickas i ett bevarat register. Delrutinerna använder call och ret. Behåll instruktionernas ordning, minnesalias, avrundning, x87-stack, register, flaggor och anroparens stack. Tillåt inga beroenden av returadressen. Hoppa över kandidater utan ändring och identiska extrakandidater.

`tools/pack-song.ps1 -Outline` jämför de ordinarie varianterna med tillgängliga outliningkandidater under samma villkor. Minsta verkliga EXE vinner. Ordinarie varianter har företräde vid lika storlek. Kombinera med `-OptimizeCalls` för separat inlining enligt §12, även av de nya delrutinerna. Utelämna aldrig befintliga alternativ och bevara skyddet för tidigare resultat vid fel.

Verifiera exakta och parametriserade block, lokala etiketter, överlapp, olika konstanter och röstplatser, frånvaro av träffar, båda precisionslägena samt bitidentisk Win32-rendering mot respektive bas. Mät packad storlek med Crinkler och renderingstid över samma stereoramar före packning, med upprepade mätningar. Redovisa även fall där basvarianten vinner.

## 15 – Normaliserade konstanter vid packning

Prova även att lagra varje unik float32-literal som exakt kan återbildas från en signerad byte n delat med 128 som en byte. Jämför bitmönster, bevara negativ nolla och övriga värden utan kvantisering. Lägg byten efter patcharna i samma normaliseringsloop och läs den återställda float32-kopian direkt i BSS. Behåll patchoffsetar och bitarna även vid delade heltalsläsningar. Ingen ny omräkning per sample. Prova EBX-basen både i .data och direkt efter spegeln i .bss. Använd absolut adress till literaler i den andra sektionen. Kandidaten får aktivera loopen även vid noll eller ett befintligt parameterläsställe.

Packningsskriptet ska automatiskt prova dessa extrakandidater via `--export-variants SONG.json DIR [--outline] --byte-pool [--extended]`. Behåll baserna och hoppa över oförändrade eller identiska extrakandidater. Kombinera med outlining och inlining. Välj en bytepool endast om hela EXE:n efter Crinkler blir mindre än bästa alternativet utan bytepool, inklusive eventuell initiering och ändrade instruktioner. Behåll koden från Snabb ASM via F6 och vanlig ASM-export oförändrad.

Verifiera båda precisionslägena mot motsvarande bas med bitidentiskt stereoljud, gränsvärden, blandade pooler, befintlig och ny loop, uteblivna träffar samt vinst, förlust och lika storlek vid packning.

## 16 – Kort random i x87

Använd samma följd enligt §6 i Rust och export vid samma frö. Tidigare frön får ge andra ljud än i föregående version. Håll tillstånd och skala intill x87-arbetsminnet utan att skriva över temporärer. Sikta på högst sex instruktioner och 16 byte inklusive ret i Win32-rutinen. Ingen extra avrundning krävs för det exakta resultatet. Kontrollera återställning, båda precisionslägena, bytepoolerna och inlining. Mät efter Crinkler med och utan inlining av random_float.

## 17 – Projektgemensam DSP-kod och utbytbart standardbibliotek

### 17.1 – Projektkod
Spara redigerbar Project Code i låten. Äldre låtar får tom projektkod och behåller sitt beteende. Samtliga patchar, inklusive fabriksnoder, ska kunna använda projektfunktioner med samma anropssyntax som lokala fn. Lokala funktioner har företräde. Tillåt anrop av tidigare definierade funktioner, avvisa rekursion, dubbletter inom samma nivå och fel antal argument. Ge begripliga fel före uppspelning.

### 17.2 – Projektminne
Project Code får deklarera `global int seed = 1;`, `global float y;`, `global float buf[64];` och `const float gain = 0.5;`. Tillåt int och float, skalära konstanter, nollinitierade arrayer och konstanta skalära startvärden. Konstanter är skrivskyddade. Använd samma indexregler som §6. Begränsa globalminnet till 1024 ord per spelare och avvisa överskridanden. Noder får läsa och skriva globala variabler direkt.

### 17.3 – Sidoeffekter
Projektfunktioner får skriva globala variabler och arrayer före return. Parametrar och resultat är float enligt §6. Evaluera argument exakt en gång från vänster till höger. Bevara ordning även för oanvända returvärden och nästlade anrop. Alla patchar i en spelare delar en instans av projektminnet i ordinarie körordning (Pre, Voice, Post). Ändringar syns direkt för senare läsningar. Vid routad förhandslyssning använder aktiva tangentbords- och MIDI-röster samma projektminne som Pre och Post. En separat inaktiv förhandslyssningspool får inte påverka låtens projektminne eller slumpföljd. Nya noter nollställer inte projektminnet. Ny spelare eller ny rendering börjar med deklarerade värden. Ingen allokering eller låsning i ljudloopen.

### 17.4 – Standard Library
Visa ett läsbart standardbibliotek i DSP med random(), fract(x), sin(x), abs(x), floor(x) och exp2(x). Tillåt primitiva operationer för exakt standardmatematik och den seedade spelargeneratorn. Oförändrade standardfunktioner får sänkas till befintliga optimerade instruktioner. Behåll §6 för äldre noder utan projektkod.

### 17.5 – Ersättning
Projektets definitioner av funktionerna i §17.4 ersätter motsvarande standardfunktioner i hela projektet. Prioritet är lokal funktion, projektfunktion, bibliotek och primitiv. Undvik rekursiv ersättning av bibliotekets egna primitiv. Använd samma regler i förhandslyssning, stack och export. Standardfunktionens kod och tillstånd behövs inte när den ersatts helt.

### 17.6 – Project DSP-editor
Ge åtkomst i designern till Project DSP med skrivskyddad Standard Library och redigerbar Project Code. Apply ska validera projektet inklusive befintliga noder innan byte. Fel får inte förstöra senast fungerande version. Cancel ska lämna projektet oförändrat. Ändringar ska kunna sparas och läsas in igen.

### 17.7 – Gemensam optimering
Låt använt projektbibliotek gå genom samma typade DSP-kompilering och optimering som nodkod. Ta bort oanvända funktioner och konstanter. Undvik att eliminera observerbara skrivningar eller ändra exekveringsordning. Dela projektminne och återkommande funktionskod mellan olika nodtyper.

### 17.8 – Anrop vid packning
Jämför inlinad projektkod med delade delrutiner för återkommande funktionskroppar automatiskt vid packning. Tillåt säker delning av identiska raka block där instruktioner, stack och sidoeffekter bevaras. Behåll inlinad kod när delning inte är säker eller inte vinner efter Crinkler. Kombinera med befintliga kandidater.

### 17.9 – Verifiering
Testa äldre projekt, lagring, fel och ångrat byte, namnprioritet, globalminne, anropsordning, delning mellan patchar, separata spelare och återställning. Jämför referens, stack och Win32 inklusive båda precisionslägena. Mät renderingstid och packad storlek med projektfunktioner.

## 18 – Maskinkod i editorn

### 18.1 – Referensmätning
Mät samma låt och buffertstorlek med referens-VM och maskinkod i release. Redovisa samplingsfrekvens, antal ramar per buffert, medel, p99, max och antal buffertar vars beräkning tar längre tid än deras speltid. Skilj beräkningstid från faktiska ljudenhetsavbrott.

### 18.2 – Inbyggd JIT
På Windows x86-64 ska editorn automatiskt kunna köra maskinkod från den validerade DSP-representationen. Behåll valbar referens-VM och automatisk VM-reserv vid otillgänglig JIT eller kompileringsfel. Använd samma DSP-källa och typade IR. Maskinkoden hålls i processminnet och optimeras för hastighet utan storleksmål. Behåll filformat och separat Win32-export.

### 18.3 – Språk och tillstånd
Bevara §6 inklusive heltal, konverteringar, fas, villkor, funktionsanrop, loopar och indexgränser. Dela maskinkod mellan identiska program men håll tillstånd per instans. Reglage och tempo läses under körning utan omkompilering.

### 18.4 – Körordning
Behåll ordning och synlighet enligt §3–4, §10–11 och §17 i uppspelning och förhandslyssning. Bevara slumpföljd, projektminne, återkoppling och röstlivslängd.

### 18.5 – Realtidsbyte
Generera kod utanför ljudtråden. Publicera färdig kod vid buffertgräns. Bevara pågående toners tillstånd vid övergång från VM till maskinkod. Ingen kompilering, låsning, allokering eller frigöring av maskinkod i ljudtråden. Strukturändringar får återställa ljudet. Enbart en parameterändring ska bevara hållna toner, effektminne och kod. Felaktig redigering får inte ersätta fungerande ljud.

### 18.6 – Nodgränser
Förbered kopplingar före uppspelning och eliminera onödigt arbete mellan noder. Behåll ordning för summering, modulationsdjup, delade noder och fördröjda kablar.

### 18.7 – Verifiering
Jämför VM och faktiskt aktiverad maskinkod automatiskt med samma insignaler och frö. Kräv bitidentiska ändliga utgångar, samma aktiva röster och samma observerbara tillstånd. Testa även byte under ton, återanvändning, reservväg och grafkopplingar.

### 18.8 – Belastningsprov
Kör reproducerbart belastningsprov med komplexa fysiska modeller, Pre, flera röster och FX. Dokumentera mätvärden, hårdvarubegränsningar och kvarstående risk för avbrott. Använd asunostra när den finns lokalt.

### 18.9 – Subnormala tal i editorn
Vid uppspelning och förhandslyssning ska både VM och JIT bryta återkoppling av subnormala f32-värden i beständiga DSP-variabler, arrayer, projektminne, nodutgångar och återläst ljud. Ersätt sådana värden med noll med samma tecken. Bevara normala tal, heltal och reglage. Ändra inte andra trådars flyttalsmiljö eller Win32-exporten. Testa en avklingande signal och kontrollera att tystnad inte underhåller subnormala värden. Mät en kort impuls följd av lång tystnad i en FX-patch med filter, flanger och reverb.

## 19 – Frekvensordnade opcodes i x87-exporten

Optimeringen gäller packad EXE-storlek. Låtformat, DSP-semantik och editorns JIT ska vara oförändrade.

### 19.1 – Frekvensunderlag

Räkna per exportkandidat efter specialisering och koddelning, innan numeriska opcodes tilldelas. Räkna varje instruktion en gång per lagrad förekomst i patchströmmarna. Dela räknare för alias till samma logiska opcode. Ta med OP_ACTIVE när den används och alla OP_END, inklusive slutet på Global-prefix. Operander, utfyllnad, escape-byte och körfrekvens under uppspelning påverkar inte statistiken.

### 19.2 – Tilldelning och hopptabell

Behåll originalet som referens. Pröva även fallande frekvens där den vanligaste instruktionen får 0, nästa 1 och så vidare, samt stigande frekvens som kontroll. Vid lika antal används ursprunglig opcode i stigande ordning. OP_END får flyttas även från 0.

Samma mappning ska styra NASM-definitioner, alias, node_table, binär patchström och alla läsare. Behåll operandvärden, ordningen på DSP-anrop och kopplingen till respektive rutin. ID 0 till 254 kodas i en byte. Från 255 används byte 255 följd av ett 32-bitars ID. Räkna om strömlängder, offsetar och Global-prefixets bytegräns efter omnumreringen.

### 19.3 – Verifiering

Kontrollera ett känt histogram med upprepade noder, lika frekvenser och operandbyte 0 och 255. Prova flyttad OP_END, Global följt av Voice, med och utan OP_ACTIVE samt ID 254, 255 och 256. Verifiera deterministisk mappning och att avkodningen ger samma instruktioner och operander. Jämför hela x87-renderingen bit för bit mot originalordningen med identiskt frö och samma precision. En avvikande variant får inte väljas.

### 19.4 – Packning och urval

`tools/pack-song.ps1` begär jämförelsen automatiskt. Vid separat export ger `synthen --export-variants SONG.json DIR [--outline] [--byte-pool] [--extended] --opcode-orders` tre ASM-filer per kandidat. Originalet behåller sitt filnamn. De andra två får suffixen `-frequency` respektive `-reverse`. Utan flaggan gäller tidigare exportordning. Dubbletter av tilläggsvarianter får utelämnas bara när hela gruppen redan finns.

Jämför de tre ordningarna för samma låt och exportstrategi med samma spelare, verktygsversioner och Crinkler-inställningar. Redovisa histogram, patchströmmens byteantal, packade EXE-byte, skillnad mot original och PCM-resultat per variant. Mät på både en liten låt och en låt med många återanvända noder. Använd gärna lokala song4.json när den finns.

Välj den minsta verifierade EXE-filen och behåll tillhörande ASM. Vid lika storlek prioriteras original, sedan fallande och sist stigande frekvens. Originalet ska alltid ingå i jämförelsen. Ingen storleksvinst förutsätts.

## 20 – Storleksanalys och vidare optimering av Win32-exporten

Målet är att minska den färdiga EXE-filens storlek per låt. Börja med baslinjen i §20.1. De åtta spåren i §20.2–20.9 följer den inledande prioritetsordningen. Om mätningarna motiverar en annan arbetsordning, dokumentera varför. Intervallen nedan är grova förhandsbedömningar i byte per packad EXE. De är varken mätresultat eller godkännandekrav och kan inte summeras. Ett försök kan också öka storleken.

### 20.1 – Storleksanalys av song.asm

- Utgå från exporten av `demos/songs/song.json`. Analysera den lokala `song.asm` när den finns och dokumentera vilken export och vilka inställningar som användes. Bevara användarens filer.
- Mät uppspelningskod, sequencer, DSP-rutiner, konstantpool, pattern- och sekvensdata, patchdata, importer och PE-header. Särredovisa registerbaserad adressering, offsetar och absoluta adresser inom respektive kategori utan dubbelräkning.
- Använd NASM-listning, sektionsstorlekar och Crinklers rapport. Skilj lagrade byte från reserverat arbetsminne. Redovisa hela EXE-filens faktiska storlek och ange när en enskild dels packade bidrag bara kan uppskattas. Kontextberoende kompression gör att delarna kan påverka varandra.
- Rangordna möjligheterna efter mätning. Jämför till exempel besparingen i en oscillator med kostnaden för hela sequencern.

### 20.2 – Låtspecifik spelare

- Kartlägg vad exportören redan specialiserar. Pröva att ta bort ytterligare oanvända funktioner och avgöra villkor vid export utifrån låtens spår, röster, routing, effekter och sekvens.
- Kontrollera även tysta spår med Global-kod, återkoppling och kvarvarande effektsvansar. Uppskattning 20–100 byte, medelsvårt.

### 20.3 – Automatisk sökning med Crinkler

- Variera ordningen på nodrutiner, konstanter och datastrukturer, placeringen av gemensamma subrutiner samt registerval och instruktionsvarianter.
- Jämför faktisk packad EXE-storlek även när två varianter har lika många opackade byte. Pröva en begränsad evolutionär sökning där de bästa varianterna kombineras och ändras vidare.
- Spara sökbudget, eventuellt slumpfrö, prövade inställningar och vinnande kombination så att resultatet kan upprepas. Uppskattning 5–80 byte, medelsvårt.

### 20.4 – Pattern- och sekvensdata

- Pröva differenskodning av velocity, längdkodning av upprepningar (RLE), delade delsekvenser, prediktion av återkommande notintervall och separata strömmar för noter och velocity.
- Jämför med befintliga patternpooler. Räkna in avkodare, tabeller och index. Kontrollera tomma rader, OFF, upprepade noter, anslagsstyrkor, blockgränser och sekvensordning.
- Mät även en tät låt med många styrvärden, exempelvis Vocal om den finns lokalt. Uppskattning 10–200 byte, svårt.

### 20.5 – Planering av x87-stacken över nodgränser

- Behåll användbara mellanresultat på x87-stacken och pröva utvärderingsordningar som minskar lagringar, omladdningar och stackbyten.
- Kontrollera stackdjup, balans vid hopp och anrop samt avrundning i valt precisionsläge. Uppskattning 10–150 byte, svårt.

### 20.6 – Register mellan DSP-noder

- Spåra vilka registervärden som fortfarande gäller vid nästa nod. Pröva att återanvända basadresser, index och temporära värden när det sparar instruktioner.
- Kontrollera anropskonvention, register som skrivs över och alla inkommande vägar till delad kod. Uppskattning 5–50 byte, medelsvårt.

### 20.7 – Kortare Win32-startkod

- Mät alternativa instruktioner och datalayouter för initiering, förrendering, WinMM-uppspelning, väntan och avslut. Räkna även med importer och PE-kostnad.
- Behåll fungerande felhantering och uppspelning till sista samplen. Uppskattning 10–60 byte, medelsvårt.

### 20.8 – Ekvivalenta DSP-uttryck

- Pröva alternativa uttryck och instruktionsföljder för samma beräkning. Beakta flyttalsavrundning, tecknet på noll, tillstånd, sidoeffekter och ordning på slumptalsanrop.
- Matematisk ekvivalens räcker inte för att garantera samma flyttalsresultat. Följ ljudkontrollen i §20.11. Uppskattning 5–100 byte, svårt.

### 20.9 – Delning av konstantdata

- Sök efter exakt samma fyra byte som en befintlig konstant i redan lagrade, oföränderliga data. Exempelvis kan `literal_7 equ sequences + 13` ersätta en separat konstant om hela ordet finns där.
- Jämför med befintlig EBX-relativ adressering och bytepoolerna i §15. Räkna med längre offsetar, relokeringar och eventuell utfyllnad. Kontrollera att datan finns kvar på rätt plats efter slutlig layout. Uppskattning 1–40 byte, medelsvårt.

### 20.10 – Direktkompilerade patchar utan dispatch

- Generera en alternativ spelare där hela patchen blir en sammanhängande specialiserad assemblerfunktion med direkta minnesreferenser. Pröva att eliminera patchens instruktionsström, `node_table` och hopp via `vm_next` när de inte längre behövs.
- Jämför med befintlig delning av nodrutiner och opcode-ordningarna i §19. Mät både låtar med många unika noder och låtar med omfattande återanvändning. Redovisa packad storlek och renderingstid.

### 20.11 – Jämförelse, verifiering och urval

- Behåll den tidigare bästa verifierade spelaren som referens. Pröva ändringarna separat och i kombinationer med samma låt, precision, frö, verktygsversioner och jämförbara packningsinställningar.
- Redovisa opackade byte, packade EXE-byte, differens mot referensen, byggtid, renderingstid och ljudresultat. Jämför hela x87-renderingen bit för bit mot referensen. Verifiera dessutom faktisk start, uppspelning och avslut när värdkoden ändras.
- Välj minsta verifierade EXE med tillhörande ASM. Behåll referensen vid lika storlek. Ett försök utan vinst dokumenteras med resultatet och får inte försämra standardexporten.
- Experiment får använda separata mätverktyg. I den ordinarie packningskedjan ska Rust-exportören generera de valbara varianterna utan krav på Python. Med `--size-variants INPUT.asm DIR` utgår exportören från befintlig Synthen-ASM och skriver kandidater i en ny katalog. Värdvalet följer med ASM-filen så att `tools/build-song.ps1` kan återbygga samma typ av spelare.
- `tools/pack-song.ps1 -SizeBudget N` får prova högst N extra kandidater efter ordinarie urval. Noll behåller tidigare arbetssätt. Utgå från den tidigare vinnaren, jämför hela PCM-strömmen och publicera bara ett mindre verifierat par. En misslyckad experimentvariant får inte ersätta referensen.

## 21 – Inbyggd storleksoptimering och packning i Synthen

### 21.1 – Exportdialog med F6

F6 i trackern och routingvyn samt knappen **Export** i trackern öppnar samma dialog. Visa exporttyp, målfil och relevanta inställningar innan användaren startar exporten. Förvalet är **Snabb ASM**. Enter ska kunna bekräfta standardvalet. Escape avbryter utan att skriva filer. När exporten startar används en ögonblicksbild av det öppna projektet inklusive osparade ändringar.

| Exporttyp | Resultat | Verktyg |
|---|---|---|
| Snabb ASM | Specialiserad NASM som med `--export-asm` | Inga externa verktyg |
| Minsta ASM | Vinnande ASM med värdval för återbygge | NASM, Crinkler och Windows SDK för x86 |
| Minsta EXE | Vinnande EXE och tillhörande ASM med samma basnamn | Samma som Minsta ASM |

De två storlekslägena jämför hela packade EXE-filer i byte bland prövade, godkända kandidater. Förklara i dialogen varför även Minsta ASM kräver Crinkler. Visa alla filer som kommer att skrivas.

Dölj precisionsval enligt §37.8. I storlekslägena kan användaren välja inlining och outlining oberoende av varandra och ange extra sökbudget 0–1000 enligt §20.11. Visa att budgeten begränsar extra försök och att noll behåller grundsökningen. Inaktivera sökreglagen för Snabb ASM. Ljudverifieringen är obligatorisk i båda storlekslägena.

Kontrollera sparad verktygssökväg och PATH när dialogen öppnas. Om Crinkler, NASM eller x86-biblioteken saknas ska båda beroende valen synas inaktiverade med en läsbar förklaring. Snabb ASM ska alltid kunna väljas. Erbjud **Bläddra** för Crinkler.exe och **Kontrollera igen**. Uppdatera valen utan omstart och kontrollera beroendena på nytt vid start. Byt aldrig exporttyp i tysthet.

### 21.2 – Gemensam packning i Rust för editor och CLI

Låt editor och kommandorad anropa samma Rust-kod. CLI ska kunna läsa en projektfil och köra båda lägena utan att öppna ett fönster. Använd samma automatiska precisionsval enligt §37.8 och stöd samma val för outlining, inlining och extra sökbudget som i §12–20. Behåll tidigare exportkommandon och skriptens anropssätt under övergången. Packningen i Synthen ska fungera utan PowerShell, Python eller separat installation av Rust.

### 21.3 – Kandidatgenerering före och efter inlining

Återanvänd Rust-exportörens strategier, opcode-ordningar, bytepooler och outlining. Flytta sökningen efter lönsam inlining och kombinationer enligt §12 till Rust. Behåll originalets struktur och metadata genom sökningen. Använd den interna representationen före ASM-generering där den ger tillgång till information som går förlorad vid förbehandling.

Pröva tillämpliga alternativ från §20 både före och efter inlining. En inlinad vinnare får inte utesluta direktkod eller sequencerspecialisering på ursprunglig struktur. Fördela en begränsad extrabudget deterministiskt mellan vägarna och redovisa hur många försök som faktiskt gjordes. Räkna identiska byggen en gång och skilj på olika värdval.

### 21.4 – Direktbygge med NASM och Crinkler

Anropa NASM och Crinkler direkt med Windows SDK för x86 enligt §7. Inkludera värdkod och verifieringsstöd i distributionen. Kontrollera verktygssökvägar innan sökningen startar. Rapportera saknade verktyg utan att påverka vanlig export. Kör i en egen temporär katalog och använd samma länkarinställningar genom hela jämförelsen. Starta aldrig den färdiga musikspelaren under sökningen.

### 21.5 – Packa först och ljudverifiera i storleksordning

Bygg en fast Float32-referens från samma projekt och slumpfrö enligt §37.8. Behåll referensens ASM och EXE som reserv. Rendera referensens x87-PCM en gång och återanvänd den inom jobbet. Fel i referensen avbryter exporten.

1. Generera och packa kandidaterna utan att rutinmässigt rendera ljud för varje bygge. Spara hela EXE-filens storlek och kopplingen till exakt rätt ASM och värdval. Uteslut misslyckade byggen.
2. Sortera lyckade byggen efter stigande byteantal med deterministisk ordning vid lika storlek. Behåll tidigare verifierad vinnare vid lika storlek. Hoppa över kandidater som inte kan slå den.
3. Prova minsta återstående kandidat först. Jämför hela x87-renderingens stereo-PCM bit för bit med referensen, inklusive längd. Avbryt jämförelsen vid första skillnad. Vid avvikelse eller renderingsfel, markera orsaken och gå vidare till nästa kandidat, även vid samma storlek som den underkända.
4. Stanna vid första godkända träff i den sorterade slutlistan. Behåll referensen om ingen mindre variant godkänns. Publicera aldrig en overifierad kandidat.

I den inbyggda packaren ska samtliga valda optimeringar inom jobbets budget vara färdigpackade innan någon ljudrendering börjar, även referensen. Låt packad storlek styra fortsatta försök vid inlining och fördelning av extrabudgeten. Pröva även en oberoende kombinationsväg utan det minsta enskilda försöket när minst två andra förbättrande försök finns. Spara alla lyckade byggen i en gemensam slutlista. Ljudfel får inte ta bort andra redan byggda alternativ eller utlösa fler byggen.

Rendera referensen först i ljudsteget. Återanvänd verifieringsresultatet för exakt samma renderingskod och inställningar inom jobbet. Diagnosläget `--verify-all` kontrollerar hela listan först efter packningen med samma urval och referens. Separata regressionstester och jämförelseskript enligt §19–20 får fortsatt kontrollera samtliga varianter.

Redovisa antal packade, ljudtestade, underkända och aldrig ljudtestade kandidater samt referensstorlek, vinnande ändringar, verktygsversioner, inställningar, tidsåtgång och slutstorlek.

### 21.6 – Progress, avbrott och säker publicering

Kör sökningen utanför ljud- och gränssnittstrådarna. Visa en förloppsindikator i dialogen från start till avslutad filskrivning. Visa aktivt steg, exempelvis export, assemblering, packning, ljudkontroll eller sparande. Visa en löpande indikator när totalen är okänd och slutfört antal av totalt antal när totalen är känd. Beräkna aldrig procent från extrabudgeten. Skilj packning från ljudverifiering och visa aktuell plats i den sorterade listan under ljudkontrollen. Under sökningen visas även kandidat, antal försök, återstående extrabudget, förfluten tid och hittills minsta verifierade EXE i byte. Visa resultat med filsökvägar och storlek, avbrott eller konkret fel. Erbjud **Avbryt** under arbetet och avsluta jobbets underprocesser. Vid fel eller avbrott ska befintliga filer förbli orörda. Publicera EXE och ASM som ett sammanhörande par med återställning om en fil är låst. Rensa jobbets temporära filer.

### 21.7 – Verifiering mot befintlig packning

Jämför med tidigare packningsskript på song.json och Glass-Harbor.json med samma verktyg, flaggor, budget och precision. Redovisa storlek, ljud och tid. Vid full sökning ska tidigare vinnare ingå som kandidat. Kontrollera särskilt fallet där inlining vinner först men en variant från den ursprungliga strukturen sedan ger en mindre EXE.

Verifiera båda lägena via editor och CLI, automatisk precisionssökning enligt §37.8, osparade ändringar, fortsatt uppspelning, återbygge av vinnande ASM, sökvägar med mellanslag, saknade verktyg, avbrott, låst målfil, lika storlek och PCM-fel sent i låten. Verifiera att F6 och knappen öppnar samma dialog, även vid minsta fönsterbredd. Kontrollera att Snabb ASM fungerar utan externa verktyg, att varje saknat verktyg inaktiverar rätt val med förklaring och att giltig sökväg återaktiverar dem utan omstart. Testa även att ett verktyg försvinner efter att dialogen öppnats. Kontrollera förloppsindikatorn med känd och okänd total, att bara verifierade storlekar visas och att ny export fungerar efter avbrott.

Jämför uppskjuten och fullständig verifiering på samma kandidatlista. Kräv samma vinnande par och mät antal renderingar och väggtid separat från packning. Om den minsta kandidaten är korrekt räcker en kandidatrendering efter referensen för en fast lista. Testa också fel på minsta kandidaten, två lika små varianter där bara den andra är korrekt, ingen förbättring, alla underkända, återanvänd verifiering och en felaktig mellanvinnare vid inlining.

## 22 – Kortare genereringstid i Win32-spelaren

Prioritet 1 är att förkorta väntan på färdigt stereoljud i exporterade Win32-låtar. Prestandamålet för den lokala Fluxerator-importen är under 23 sekunder på jämförbar hårdvara. Redovisa avståndet till målet även när det inte nås. Behåll referensrenderingen och storleksvalet i §21. Mät kostnaden i packade byte för varje tidsvinst.

### 22.1 – Reproducerbar tidmätning och profilering

Mät med QueryPerformanceCounter direkt runt ett fullständigt renderingsanrop med nyinitierat tillstånd. Håll assemblering, länkning, uppackning, filskrivning och WinMM-uppspelning utanför intervallet. Kör serierna utan konkurrerande renderingar, växla ordning mellan referens och kandidat och redovisa minst tre körningar per variant med median och spridning. Ange CPU, revision, indata, samplingsfrekvens, antal stereoramar, precision, verktyg och flaggor. Mät även tid per stereoram. Profilera instrument, FX, sequencer och tysta partier separat vid behov. Bekräfta vinster utan profileringskod.

Förstudien på cb124c3 använde 44 100 Hz och en enda tidmätning per variant. Packningen använde Crinkler 3.0b INSTANT med HASHTRIES 1 och HASHSIZE 4. Resultaten är jämförelsepunkter, inga fasta testgränser.

| Variant | Sekunder | Packade byte |
|---|---:|---:|
| 4klang original | 23,34 | 2 603 |
| Synthen referens | 100,45 | 9 352 |
| x87 med 24 bitars signifikand och 957 färre avrundningspar | 86,99 | ej mätt |
| Skydd på 1 037 lagringsställen | 41,29 | 11 429 |
| Skydd på 422 utvalda lagringsställen | 57,80 | 10 760 |
| 24 bitars signifikand och fullt skydd | 52,58 | 11 354 |

Synthen renderade 5 968 421 stereoramar. Alla fyra försöken gav bitidentisk PCM mot Synthens referens för denna låt. Originalet renderade 5 967 600 ramar med USE_SECTIONS av för testlänkaren. Det är en separat hastighetsjämförelse. Använd enbart Synthens egen referens som facit för ljudet. Lokala musikfiler ska inte krävas av automatiska tester.

### 22.2 – Subnormaler i x87

Mät var subnormala f32-värden uppstår och återläses i filter, delay, flanger, reverb, arrayer och återkoppling mellan noder och lanes. Jämför oskyddad referens, brett skydd och riktat skydd vid återkoppling. §18 gäller fortsatt editorn. Utvärdera skydd i Win32 som separata kandidater enligt §22.6. Förlita dig inte på att MXCSR styr x87.

Ersätt enbart subnormala flyttal med teckenbevarad nolla. Testa båda tecknen, ±0, minsta och största subnormal, minsta normala tal, heltalsdata och befintlig hantering av icke-finita värden. Mät impuls följd av lång tystnad och en låt utan återkoppling. Testa en signal som senare förstärks till hörbar nivå så att felaktig nollning upptäcks.

### 22.3 – Inaktiv DSP

Pröva tidiga returer för oscillatorer och envelopes med 4klangs aktivitetskontroller som förebild. Utebliven gate eller tyst utgång räcker inte som bevis för inaktivitet. Bevara release, återanslag, fas, aout, röstfördelning, slumpföljd, projektminne och modulation från tysta spår. Kontrollera särskilt att delay och reverb fortsätter klinga över OFF och patterngränser. Behåll ordinarie körning när sidoeffekter är okända.

### 22.4 – x87-stack och minnestrafik

Mät lagring och återläsning av mellanresultat, registerspill, indexberäkningar och växling av avrundningsläge. Pröva längre uttryck på x87-stacken och heltalsoperationer för bevisat heltalstypade räknare och ringbuffertindex. Bevara operandordning, stackdjup, gränskontroller och anroparens FPU-miljö. Kontrollera båda precisionerna, avrundningsgränser, underflöde, överflöde och jämförelser som styr grenar. En 24-bitars signifikand ger inte samma exponentområde som f32.

### 22.5 – Beräkningar utanför sampleloopen

Pröva att förberäkna exempelvis frekvenssteg, envelope-tider och filterkoefficienter vid export eller anslag när beroendena tillåter det. Testa konstanta värden mot samplevis modulation, återanvända röster och projektvariabler som skrivs av andra spår. Bevara evalueringsordning och sidoeffekter. Mät tidsvinst och extra tillstånd per röst.

### 22.6 – Verifiering och urval

Hastighetsförsöken ska även kunna utgå från den storleksoptimerade ASM som packaren sparar. Behåll denna som referens och bevara värdval och precision. Hantera NASM:s förbehandlade indrag och inlinad sequencer. Pröva selektivt denormalskydd tillsammans med aritmetik utan extra cache. Aktivera inte förkortad f32-avrundning för förbehandlad kod om det inte går att identifiera f32-läget. Verifiera hela PCM-strömmen innan en variant används. Den vanliga storlekssökningen ska fortsatt välja minsta verifierade EXE.

Mät varje förändring separat och i kombination. Jämför hela stereoströmmen bit för bit med oförändrad Win32-referens för samma låt och precision. Kontrollera även antal ramar, upprepad rendering, ABI och buffertgränser. Förkasta avvikande kandidater och behåll referensen när ingen verifierad förbättring finns. En lyckad jämförelse gäller bara den testade låten och konfigurationen. Snabb ASM utan externa verktyg får inte förutsätta att en sådan kontroll har körts.

Verifiera på song.json, Glass-Harbor.json och syntetiska gränsfall. Kör även song3.json och Fluxerator när de finns lokalt. Redovisa median, tidsvinst, packad EXE-storlek och ändring i byte mot samma referens. Kontrollera att vinnande ASM kan byggas om med ordinarie uppspelare. Behåll minsta verifierade EXE som urval för befintlig storleksoptimering. Beslut om ett separat hastighetsval i editor och CLI tas efter mätningarna.

## 23 – Återanvändning av DSP-operationer

### 23.1 – Import som nodgraf

Det lokala 4klang-exemplet ska kunna konverteras till en separat låtfil med redigerbara, återanvändbara operationsnoder och kablar. Bevara ordning, modulation, röstminne, slumpföljd, FX och mönster från tidigare Synthen-import. Ren stackomkoppling får bli kablar. Jämför hela renderingen bitvis mot tidigare Synthen-import. Publicera inte låtdata i repot.

### 23.2 – Parametriserad DSP-ström

Med högst 252 literaler ska varierande konstantreferenser i strömmen kunna lagras som ett byte per index inklusive plats för fyra temporära ord. För större tabeller ska adresserna behållas. Skydda index mot senare omplacering utanför tabellen eller till annan sektion.

Vid vald outlining i storlekssökningen ska exportören även pröva att dela återkommande raka x87-block med flera olika operander inom och mellan kodnoder. Generera gemensamma rutiner med kompakt operandström per anrop. Bevara ordning, avrundning, register, flaggor och minnesåtkomst. Dela inte över kontrollflöde, okända instruktioner eller osäkra adresser. Begränsa sökningen och ge deterministiskt resultat. Behåll vanliga alternativ och följ §21.5 vid val. Verifiera med olika adresser, överlappande träffar, avgränsningar och bitidentisk Win32-rendering. Mät storlek och tid separat för graf och ström.

## 24 – Kompakt DSP-interpreter

Målet är att minska den färdigpackade Win32-spelaren genom att välja representation per DSP-block. All kod ska härledas från projektets DSP och dess kompilerade operationer. Ingen del får förutsätta ett visst instrument, nodnamn eller låtformat från 4klang. Låtfil, editorljud och Snabb ASM ska fungera som tidigare.

För den lokala Fluxerator-grafen är utgångsvärdet 6 912 byte med Crinkler INSTANT och ordinarie värd. Delmålet är 5 120 byte och det långsiktiga målet 4 096 byte. Originalspelarens 2 603 byte är en jämförelsepunkt. Storlekarna är riktmärken, inga godkännandekrav. Mät om referensen med samma verktyg och inställningar som kandidaterna.

### 24.1 – Gemensam bytekodstolk

Identifiera återkommande operationer inom och mellan kodnoder. Pröva tre representationer per block, direkt maskinkod (Native), delad parametriserad maskinkod (Shared enligt §23.2) och en kompakt instruktionsström (Bytecode). Den sista ska kunna kombinera olika operationer i olika ordning med samma uppsättning rutiner. Generera bara de opcodes och rutiner som används. Utelämna tolken helt när ingen bytekod används.

Definiera in- och utgående stackdjup, register, flaggor och minnesåtkomst för varje block. Bevara ordning för sidoeffekter, slump, återkoppling och tillstånd. Använd direktkod där exempelvis hoppmål, alias eller stackeffekt inte kan hanteras säkert. Verifiera blandade övergångar i samma nod och delning mellan noder med skilda tillstånd.

### 24.2 – Kompakt parameterström

Pröva 8-bitars operander för parametrar, literaler och index. Välj bredare kodning eller befintlig representation när värdet inte ryms. Kontrollera räckvidd efter slutlig layout, inklusive reserverade koder och temporärlagring enligt §23.2. Testa noll, största giltiga index, nästa index och en blandning av korta och breda operander utan att tappa positionen i strömmen.

### 24.3 – Implicit adressering av nodminne

Härled minnesadresser från aktuell instans och känd layout där explicita adresser kan utelämnas. Bevara gränserna mellan röst, spår, Global, FX-lane och projektminne. Verifiera samma rutin i samtidiga röster och olika lanes, inklusive återtriggning, fördröjd återkoppling och stora arrayer.

### 24.4 – Delade delay- och filterrutiner

Identifiera återkommande beräkningar för exempelvis ringbuffertar och filter i kompilerad DSP. Dela koden när parametrar och tillstånd kan bindas utan ändrad semantik. Verifiera impulssvar, olika buffertlängder, omslag, läsning utanför intervallet, modulation och effektsvansar. Ett nästan likadant block med annan beräkningsordning ska behålla sitt eget beteende.

### 24.5 – Färre x87-avrundningar

Pröva att ta bort överflödiga lagringar och återläsningar inom block och vid övergångar mellan representationer. Bevara vald precision och x87-miljö. Kontrollera särskilt avrundning före jämförelser, heltalskonvertering, återkoppling, mycket små värden och delade utgångar. Testa både f32 och utökad precision mot respektive referens.

### 24.6 – Stackbaserad signalrouting

Pröva att föra signaler direkt på stacken mellan operationer när användningsordningen tillåter det. Behåll explicit lagring vid behov för flera läsare, fördröjda signaler och beständigt tillstånd. Verifiera förgreningar, summor, stereo, kanalbyte, maximal stackbelastning och fall där nästa operation skulle överskrida stackens kapacitet.

### 24.7 – Automatiskt urval och verifiering

Använd samma sökning i F6 och CLI vid storleksoptimering. Behåll ordinarie alternativ. Rangordna möjliga blockval med hänsyn till engångskostnaden för tolk, rutiner och tabeller samt kostnaden per användning. Pröva även kombinationer där flera block delar denna kostnad. Begränsa sökningen deterministiskt, undvik identiska byggen och följ §21 för budget, förlopp och avbrott. Redovisa antal byggen och ljudkontroller.

Låt hela EXE-filens storlek efter Crinkler avgöra enligt §21.5. Packa först, kontrollera därefter kandidater i storleksordning mot samma referens. Testa att en mindre kandidat med ljudfel förkastas och att tidigare vinnare behålls när ingen förbättring verifieras.

Mät varje teknik separat och i kombination på song.json, Glass-Harbor.json, syntetiska gränsfall och den lokala Fluxerator-grafen när den finns. Redovisa rå kod, data, reserverat minne, packade byte och skillnad mot referensen. Verifiera hela PCM-strömmen bitvis, antal ramar, upprepad rendering, ABI, buffertgränser och återbygge från sparad ASM. Mät renderingstid separat enligt §22 med upprepade körningar utan parallella byggen eller renderingar. Redovisa median och eventuell tidskostnad även när filen blir mindre.

## 25 – Gemensam verktygsrad och sidflikar

Visa gemensam Play/Stop och flikarna Tracker, Instrument, FX, DSP och SETTINGS. Placera flikarna direkt efter Play/Stop. Högerjustera flikens åtgärdsknappar till höger om flikarna enligt §33. Markera aktiv flik tydligt. Alla val ska vara läsbara och klickbara även vid minsta fönsterbredd.

Open Song och Save Song använder befintliga låtdialoger och inkluderar pågående patchändringar. Play/Stop använder samma transport som F5. Håll åtgärder för enskild patch tydligt åtskilda från låtknapparna. Behåll sidans egna reglage i en kompakt andra rad. Verktygsraden får inte skymma innehållet eller reagera genom modala dialoger.

Tracker visar patterneditorn, Instrument öppnar patchen på valt spår och FX visar FX-lanes inklusive Master. Ett klick väljer sidan direkt, även under uppspelning. Klick på en redan aktiv huvudsida ska inte växla tillbaka. Ersätt äldre dubbla sidknappar och routingflikar. Bevara F2, F4, F5 och F6 samt befintlig redigering av en FX-patch med återgång via F2. Från en sådan underliggande patchvy ska Instrument alltid kunna visa det valda spårets instrument. Flikbyte ska bevara transport, redigeringar och valt spår.

Verifiera ritning och träffytor vid minsta och större bredd, direktbyte mellan alla fem vyer, upprepat val, val från redigering av en effekt, låt- och patchåtgärder samt uppspelning under flikbyte.

## 26 – Nodbibliotek i instrumentpanelen

Ersätt den fasta vänsterlistan med Osc, LFO med flera och den separata gallerivyn med ett enda permanent nodbibliotek till vänster i patchvyn. Håll graf och verktygsrad synliga och redigerbara. Behåll Mellanslag för snabbsökning vid pekaren. Använd Synthens mörka färger med tydlig markering av aktivt val.

Placera ett sökfält överst, kompakta filter för alla, projekt, favoriter, senaste och egna noder, samt synliga fabrikskategorier. Visa träffantal, rullning och en kolumn med proportionerliga miniatyrer, namn, kategori och klickbar favoritstjärna. Visa en större verklig nod med information vid hovring. Behåll Load Node, Save Node, högerklick för bild och taggar, samt samtliga tidigare tillgängliga noder. Dra från en träff för att placera i grafen. Code ska fortfarande öppna ett nytt kodutkast och Remove Selected ska vara åtkomlig. Sökning ska även fungera med tangentbord enligt §5 och §10. Avsluta inmatningsfokus när användaren återgår till grafen. Bevara modalitet för detaljer och kodredigering.

Prova minsta och större fönster, mus och tangentbord, rullning utan grafzoom, infogning, sökning, favorit, projektuppdatering och byte mellan panel, graf och snabbsökning. Verifiera att panelen inte stjäl grafens inmatning eller täcker verktygsrad och nedre redigeringsyta.

## 27 – Kompakta noder och noddialog

Alla noder i instrument-, Global- och FX-grafer visas och träfftestas som Compact oavsett sparat läge. Det gäller även nyskapade, importerade och äldre noder. Ta bort lägesväxlaren. Bevara positioner, kopplingar, ljud och kompatibilitet med sparade filer. Behåll Expanded för bibliotekets miniatyrer och förhandsvisning.

Dubbelklick på nodens titel eller kropp öppnar en noddialog för just den instansen. Enkelklick markerar. Flytt, kabeldragning och klick på olika noder ska inte öppna dialogen. Visa namn, redigerbara parametrar med aktuella värden och väljare, Edit DSP, Make Unique, redigerbart namn och stängning. Visa tydligt om parametrar saknas. Signalportar är inga reglage. Alla 16 parametrar ska gå att nå även i minsta fönster. Använd befintliga intervall, steg, enheter och liveuppdatering enligt §5. Ändringar hörs under uppspelning utan omstart och ligger kvar efter stängning. Visa fel om en ändring inte kan genomföras.

Följ §76 för flyttbara nodfönster, fokus, stängning och interaktion med bakomliggande graf. Behåll provspelning med tangentbord och MIDI enligt §2 samt panik via F12. Edit DSP öppnar befintlig kodeditor för vald nodtyp enligt §29. Behåll bibliotekets Edit All Instances. Verifiera öppning, stängning, reglage, väljare, kodredigering, namnbyte, kablar, minsta och större fönster samt sparade visningslägen.

## 28 – Nodfärg och portform

Bestäm grafnodens accent från de deklarerade portar som finns i designerns nodmodell efter kompilering. Använd samma regel för fabriksnoder, redigerade noder och egna DSP-noder. Räkna vanliga signalingångar (`in`) och kopplingsbara signalutgångar (`out`), oberoende av kablar, portantal, namn, Voice/Global, nodtyp och parametervärden. Externa ljudbussar är inte grafportar. Ignorera `param`, `nparam` och `modin` när grundfärgen väljs.

| Vanlig ingång | Utgång | Grundfärg |
|---|---|---|
| Nej | Ja | Grön #5CE9BC |
| Ja | Ja | Gul #FFBC68 |
| Ja | Nej | Röd #ED90AF |
| Nej | Nej | Blå #81B9FF |

Minst en `modin` ger full grundfärg. Utan `modin` blandas 25 % neutralt grått (#808080) in i varje RGB-kanal, avrundat till närmaste heltal. Använd samma accent för nod, noddialog, genererad miniatyr, förhandsvisning och kablar från noden. Bevara egna bilder och tillfällig markering vid koppling.

Rita `modin` som diamanter och vanliga in- och utgångar som cirklar i graf och genererade förhandsvisningar. Behåll portarnas träffytor och skillnaden mellan ledig och ansluten ingång. Visningen ska följa ändrade portdeklarationer vid Apply utan ny metadata eller ändringar i ljudmotor, filformat eller export.

Verifiera samtliga åtta kombinationer med och utan modulering, portformer, oförändrad färg vid kabeländringar, uppdatering efter kodredigering samt fabriksnoder och egen kod med samma portar.

## 29 – Delade noddefinitioner och Make Unique

En nod är en instans av en projekttyp. Upprepade infogningar av samma typ delar DSP-definition och typnamn i hela projektet, inklusive FX. Räkna varje nod i varje patch en gång även om flera spår använder patchen. Instanser har egna värden, modulationsdjup, kablar, positioner, metadata och DSP-tillstånd. Edit DSP öppnar typens kod och visar antalet berörda instanser. Apply uppdaterar alla dessa atomiskt enligt §5. Endast Code från biblioteket ger alltid ett nytt typ-ID per infogning, även vid identisk kod. Tilldela det när utkastet godkänns. Flera infogningar av samma externa nodmall ska dela projekttyp och följa projektets ändringar, utan att filen på disk ändras. En ny instans från Project följer vald definition, även en avskild typ. Nya instanser av en fabriksnod ska använda projektets uppdaterade definition om dess ursprungstyp finns kvar. Det gäller även i nya instrument-, Global- och FX-mallar. Validera mallens kablar före infogning. Oförändrade fabriksfiler används i andra projekt. Typer utan instanser behöver inte behållas.

Dubbelklick visar noddialogen. Ersätt Rename med ett direkt redigerbart namnfält i rubriken. Klick aktiverar, Enter bekräftar och Esc avbryter namnändringen utan att stänga dialogen. Visa namnkollisioner och ogiltiga namn i dialogen. Textinmatning ska inte spela noter. Bevara tangentuppsläpp och F12. Sidfoten visar alltid korrekt antal som 1 instance eller N instances, även vid fel. Visa även N x Shared code när N är större än noll. N räknar andra distinkta nodtyper med samma normaliserade DSP enligt §5, en gång per annan typ oavsett antal instanser. Uppdatera direkt vid Make Unique och vid nästa öppning efter kodredigering. Tre typer med 4, 2 och 1 instanser av samma DSP visar alla 2 x Shared code. Visa Edit DSP, Make Unique och stängning utan överlapp vid minsta bredd och upp till 16 reglage.

Make Unique är inaktiv med en instans. Med flera instanser får bara vald nod en beständig egen typ och ledigt namn med suffix #2, #3 osv. Behåll dialogen öppen och uppdatera antalet och Project-listan. Varken namnbyte eller avskiljning får ändra parametrar, kablar, pågående ljud eller andra typers identitet. Skilda typer får inte återförenas bara för att deras normaliserade DSP är lika, inte heller efter Apply eller sparning och återladdning.

Spara typidentitet i projektets noder. Läs äldre filer utan identitet med §5:s normaliserade gruppering. Undvik att orelaterade definitioner kopplas ihop vid import. Exportören får fortsätta dela identisk kompilerad DSP oberoende av redigeringsidentitet.

Verifiera delning och avskiljning inom och mellan patchar, kompatibla individuella värden, atomiskt avvisade ändringar, återinfogning, gamla och nya filers beteende, oförändrad ljudgenerering och exportdelning samt dialogens fält, antal, fokus och knappar.

## 30 – Explicit typ för lokala DSP-variabler

Använd endast `float` och `int` för lokala variabel- och arraydeklarationer i noder enligt §6. Ta bort nyckelordet `state` och den särskilda bindningstypen för dessa deklarationer. Ordet får användas som vanligt variabelnamn. De tidigare deklarationerna `state z;`, `state float z;` och `state int n;` ska nekas utan automatisk omskrivning vid inläsning.

Behåll startvärden, beständighet mellan samples och tillståndets omfattning för skalärer och arrayer. Bevara projektgemensamma variabler och konstanter enligt §17. Verifiera syntaxen, värden över flera samples, projektminne och funktion i VM, kompilator och export. Uppdatera medföljande kod, generatorer, tester och hjälp till den explicita syntaxen.

## 31 – Tillfälligt borttaget demomaterial

Ta bort hela katalogen `demos/`. Bygge, vanlig testkörning och CLI-export av ett enkelt inbyggt exempel ska fungera utan externa filer. Historiska jämförelser som kräver specifika låtar eller patchar körs separat som ignorerade tester med sökvägen till den tidigare katalogen i `SYNTHEN_DEMO_DIR`. Behåll fristående tester aktiva. Uppdatera dokumentation och berörda verktyg.

## 32 – Visningsnamn för DSP-portar

`in`, `out` och `modin` får ett valfritt visningsnamn inom dubbla citattecken efter identifieraren, exempelvis `modin drivemod "Driver";`. Visa namnet på nodens port. Utan angivet namn visas variabelnamnet exakt som skrivet. Behåll identifieraren i DSP-uttryck och bevara kopplingar och ljud vid namnändring. Metaportarna `audioin` och `audioout` lämnas oförändrade. Testa alla tre med och utan visningsnamn.

## 33 – Flikverktyg och hjälprader

Dölj kortkommandon i hela gränssnittet men behåll tangentfunktionerna. Ta bort listan under Patch Pool. Visa kolumnens innebörd och användning under patterndatan efter markörens position. OCT får minus och plus som JUMP med samma gränser som tangentstyrningen.

Tracker har NEW SONG, OPEN SONG, SAVE SONG, EXPORT i den ordningen. Bekräfta före NEW SONG. Avbryt lämnar låten orörd. Visa inga patchknappar i routinglistorna. NEW SONG och programstart ger samma nya låt med ett spår och den enkla startpatchen. I Instrument och FX har patchredigeraren NEW, OPEN PATCH, SAVE PATCH och zoomprocent följd av HOME i den ordningen. Visa OPEN NODE i biblioteket och antal noder och kablar i patchvyns statusrad. Behåll en andra verktygsrad per flik. DSP är en egen sida för projektets DSP enligt §17.6. Bevara DSP-utkast vid flikbyte och rensa dem vid låtbyte.

## 34 – Projektgemensamma ackumulatorer och noderna READ och ACCUMULATE

### 34.1 – Projektminne per sample

Deklarera skalära ackumulatorer i Project Code med exempelvis `accum float reverbSend;`. Alla patchar och röster i samma spelare delar värdet enligt §17.2–17.3. Varje stereosample börjar med positiv noll i varje använd ackumulator, innan någon patch körs. Nollställ en gång per sample, även under tystnad. Blockgränser, kanaler, spår och nya noter får inte orsaka extra nollställningar. Vanliga `global` behåller sitt värde enligt §17. Använd samma projektminne för båda. DSP-kod får läsa, tilldela och addera till båda typerna. Deklarera `accum float` utan initialvärde. Reservera `BPM` för tempo enligt §6 vid nya ackumulatordeklarationer. Visa inte äldre projektvariabler med det skuggade namnet i nodernas väljare. Samma beteende gäller för förhandslyssning, referens-VM, JIT och export.

### 34.2 – READ och ACCUMULATE

Låt användaren välja en skalär `global float` eller `accum float` från projektets deklarationer i båda fabriksnoderna. Välj den första giltiga deklarationen i källordning vid insättning. Saknas en giltig variabel, avbryt insättningen och hänvisa till DSP. Visa namnet på porten och låt användaren byta variabel per instans i noddialogen. Spara valet med patchen och validera det mot projektkoden. Avvisa borttagning eller inkompatibelt typbyte av en bunden variabel. Vid egen ändring av nodens DSP-kod övergår noden till vanlig kodredigering. Samma nodtyp och val delar definition enligt §29. Fabriksbiblioteket erbjuder fortsatt nya noder med variabelväljare. READ ger det aktuella värdet på sin signalutgång. ACCUMULATE adderar signalen på sin ingång till valt värde vid varje körning. Behandla additionen som en sidoeffekt även utan utgående kabel. Bevara ordningen mellan additioner och läsningar. En läsning ser alla bidrag som redan har körts för variabeln. En läsning tömmer aldrig ackumulatorn.

Exempelvis kan flera instrumentröster bidra till `reverbSend`. En efterföljande FX-patch läser summan via READ. Nästa sample börjar med noll även om alla röster då är inaktiva.

### 34.3 – Eliminering vid export

Analysera hela låten inklusive projektfunktioner och åtkomst från DSP-kod. Ta bort oanvända ackumulatorer helt ur den specialiserade spelaren, inklusive minne, nollställning och instruktioner. Ersätt läsningar utan möjliga skrivningar med positiv noll. Om värdet aldrig läses får lagring och rena beräkningar som bara bidrar till värdet tas bort. Bevara observerbara sidoeffekter, inklusive slumpföljd. Behåll nollställning och vanliga additioner för levande ackumulatorer. Inför ingen särbehandling av första skrivningen.

### 34.4 – Verifiering

Kontrollera läsning före, mellan och efter bidrag från flera röster och spår. Verifiera att 0,25 och 0,5 ger 0,75 i FX och att ett efterföljande sample utan bidrag ger positiv noll. Kör även över blockgräns och med en beständig global variabel som kontroll. Jämför samma fall i VM, JIT och export. Kontrollera genererad kod, minneslayout och packad storlek med och utan oanvänd deklaration. Testa även en oläst summa vars indata påverkar senare ljud genom en sidoeffekt.

### Avgränsning och öppna frågor

Fasen ändrar inte befintlig Global- eller FX-routing. Borttagningen av låtens Global-patchar behandlas i §36. Automatiska anrop av `post_sample()` samt nodstöd för ytterligare variabeltyper och arrayer är öppna frågor.

## 35 – Gemensam signalstack och standardoperatorer

### 35.1 – Befintlig stack och avgränsning

Utgå från §19, §20.5 och §24.6. Patchströmmen anropar nodrutiner, länkar för enkla kablar kan redan ta bort en lagring och en laddning, och den kompakta DSP-tolken har egen dispatch. Utöka exporten utan ändrat filformat, synliga hjälpnoder, ändrad DSP-syntax eller ändrat ljud i editorn.

### 35.2 – Stackkontrakt

Beskriv hur många värden varje operation behöver, nettoändringen och maximal samtidig belastning. Kontrollera varje nods in- och utgående djup, hoppmål, anrop och tom stack vid programslut inklusive gränsen mellan Global och Voice. Bevara ordning, typer och avrundningspunkter i Float32 och Extended.

### 35.3 – Standardoperatorer

Använd logiska operatorer för DUP, DROP, SWAP, PICK n, EXCH n, ADD, AVG, LOAD, STORE, KEEP och ACCUM. DUP och SWAP är specialfall av PICK och EXCH. STORE och ACCUM förbrukar värdet, KEEP skriver utan att poppa. Använd befintliga operationer eller direkta x87-instruktioner när de räcker. Sammansatta operatorer får sänkas till flera instruktioner. Ingen fast numerisk opkod eller rutin krävs för en inlinad operation.

### 35.4 – Livslängd över nodgränser

Behåll ett användbart resultat på stacken fram till sista säkra läsningen. Stöd flera läsare i senare noder genom att kopiera ett levande värde från rätt djup och konsumera originalet vid sista användningen. Ändra aldrig ordningen mellan noder, additioner, slumpanrop eller projektminnesoperationer.

### 35.5 – Stackbudget och minne

Respektera x87:s åtta platser inklusive temporärer och skydda värden under aktuell operation. Använd säker minnesväg vid osäker analys, villkorliga skrivningar, återkoppling, delat eller beständigt tillstånd och för hög stackbelastning. Behåll fungerande lagring för andra läsare. Ta bort frigjorda platser ur exportlayouten.

### 35.6 – Kanalhantering och summering

Direktöverför lika kanalbredder i ursprunglig ordning. Mono till stereo duplicerar värdet, stereo till mono beräknar `(left + right) * 0.5` i vald precision. Stöd kanalbyte, summering och ackumulering. Tillämpa på befintliga grafuttryck och utgångar med den semantiken. En okopplad port har fortsatt implicit noll. Ingen automatisk ändring av befintlig routing.

### 35.7 – Exportlokala opkoder och packning

Tilldela numeriska opkoder separat för varje exports slutliga lagrade strömmar. Räkna efter stackplanering, specialisering, delning och alla ändringar som påverkar strömmen, även vid inlining. En ändring enbart i en rutinkropp påverkar inte patchströmmens frekvenser. Räkna varje dispatchdomän för sig. Använd samma mappning i ström, definitioner och hopptabell. Utelämna oanvända operatorer och rutiner. Följ §19 för nodströmmen inklusive alias, OP_END och utökade ID. Jämför originalordning, vanligast först och minst vanlig först även för den kompakta DSP-bytekodens använda operatorer. Behåll deterministisk ordning vid lika antal och tillåt en reserverad slutkod i den interna tolken. Behåll jämförelsen av direktkod, delade rutiner, inlining och bytekod i packaren. Välj minsta ljudverifierade EXE med Crinkler enligt §21 och §24.

### 35.8 – Verifiering

Testa kedjor, flera läsare, stereo, kanalbyte, summa, beständigt minne, hopp, loopar och gränsen vid åtta värden. Kontrollera att frekvenser och tabeller följer varje enskild export och att olika mappningar kan ge samma ljud. Jämför bitidentisk PCM inom respektive precision mot säker referens. Redovisa packad storlek och renderingstid för representativa prov med angiven metod. Dra inga generella slutsatser av ett enstaka prov.

## 36 – Avveckling av Global-fliken och förstudie av gemensam FX-patch

### 36.1 – Beslut om Global

Ta bort Global-fliken och låtens Global-lanes med tillhörande Global-patchar enligt §11. Efter ändringen ska Play/Stop följas av Tracker, Instrument, FX och DSP i den ordningen. Uppdatera även navigering och kortkommandon så att de inte öppnar den borttagna vyn. Beslutet ersätter motsvarande krav i §11 och §25 när fasen genomförs.

Behåll spårlokal Global i instrument enligt §10 och projektets DSP-funktioner, `global`, `accum`, READ och ACCUMULATE enligt §17 och §34. Kontrollera att en spårlokal nod fortfarande delas mellan spårets röster och att projektminnet fungerar i förhandslyssning och export utan Global-lanes.

### 36.2 – Kompatibilitet och öppna frågor

Synthen är i förhandsversion. Äldre låtar med låtgemensamma Global-patchar, Global-lanes eller beroenden av deras namngivna signaler och återkoppling behöver inte stödjas eller migreras. Avvisa sådana låtar med ett tydligt felmeddelande innan den öppna låten ersätts. Kontrollera att originalfilen och den öppna låten förblir oförändrade. Spårlokal Global och projektets DSP-minne är inte skäl att avvisa en låt.

Ta bort Global Input och Global Output samt DSP-deklarationerna `globalin` och `globalout`. De ska inte längre kunna skapas eller kompileras. Detta ersätter §11 för dessa signaler.

### 36.4 – Automatisk pre_sample i projektkod

Tillåt en valfri `fn pre_sample()` utan argument i Project Code. Kör den automatiskt exakt en gång per stereosample, även i tystnad. Nollställ först använda accum enligt §34, kör sedan pre_sample, därefter instrumentens spårlokala Global, Voice och Post, sedan FX och till sist stereoutmatning. En ackumulator kan därmed få ett startvärde. Vanliga global behåller sitt tillstånd mellan samples. Ingen extra körning vid blockgräns, notstart eller för ytterligare kanaler, spår eller röster. Funktionen får avslutas utan return. Tillåt även ordinarie returvärde som ignoreras. Den reserverade funktionen får inte anropas manuellt.

Kontrollera funktionens VM-budget för en instans innan låten eller projektkoden ersätts. Ett överskridande ska lämna det aktuella projektet orört. Verifiera delat projektminne och samma ordning i VM, JIT, förhandslyssning och export, även med flera spår och över blockgränser. En saknad funktion ska inte medföra genererad DSP-kod. Exportören får eliminera anrop utan observerbar effekt.

### 36.3 – Förstudie av gemensam FX-patch

Undersök en gemensam FX-graf med namngivna mono- och stereoingångar, summering från flera spår och automatisk kanalhantering enligt §35.6. Jämför med dagens lanes avseende packad storlek, renderingstid, återkoppling, ljud och kompatibilitet. Val av gränssnitt, migrering och eventuell ersättning av lanes är öppna produktbeslut.

Mät som ett isolerat experiment utan att ändra användarens routing. Jämför samma seriella effekter som separata lanes och som en graf. Jämför dessutom parallella ingångar med flera spår till samma monoingång, asymmetrisk stereo, pulser följda av tystnad och återkoppling med ett samples fördröjning. Kontrollera båda kanalerna för hela renderingen mot en oberoende beräkning. Använd samma Float32-export, opkodordning och packningsinställningar på båda sidor. Redovisa medianen efter uppvärmning, EXE-byte och vilka begränsningar prototypens ingångar har. Ingen storleksvinst förutsätts.

## 37 – Signalingångar, konstantoperatorer och temporär lagring

När fasen genomförs ersätter §37 äldre krav på `modin`, diamantportar, obligatorisk nolla för alla okopplade ingångar och avvisning av uttryck med fler än åtta samtidiga värden. Äldre beskrivningar gäller fortfarande som underlag för migrering. Den fysiska x87-stacken har fortsatt åtta platser.

### 37.1 – Val av konstantoperator

Efter konstantvikning får exporten använda följande logiska operatorer för kvarvarande Float32-konstanter. Varje operator lägger ett värde på stacken utan att förbruka något. Storlekarna gäller bytekod med enbytesopkod.

| Operator | Operand | Byte totalt | Värde |
|---|---|---:|---|
| `OP_0` | Ingen | 1 | Positiv noll via `fldz` |
| `OP_1` | Ingen | 1 | Positiv ett via `fld1` |
| `OP_NCONST` | Signerad byte n | 2 | n / 128 |
| `OP_CONST` | 32 bitar | 5 | Ursprungligt Float32-bitmönster |

Använd kortform endast om avkodningen ger exakt samma bitmönster. Exempelvis ger `OP_NCONST -32` värdet −0,25 och `OP_NCONST 32` ger 0,25. Intervallet är −1 till 0,9921875. Positiv ett kräver en annan form. Bevara negativ noll och avrunda aldrig till närmaste normaliserade värde. En okopplad `in` kan ge `OP_0` om nollan fortfarande behövs. Välj motsvarande konstantoperator för ett uttryckligt standardvärde enligt §37.4.

### 37.2 – Normaliserade värden i minnet

Operanden i `OP_NCONST` kodar värdet. I befintlig Float32-spegel enligt §15 bestämmer operandens byteposition i patchströmmen var det förberäknade värdet läses. Behåll även befintlig direktomvandling som jämförelse.

Pröva som alternativ en tabell med 256 Float32-värden i BSS (1 024 byte), fylld en gång vid uppstart. Indexera med operandens råa byte och tolka den som signerad vid beräkning av tabellvärdet. Byte 224 motsvarar −32 och läser därför −0,25. Undvik omräkning per sample i tabellvarianten.

### 37.3 – Opkodordning, packning och verifiering

Följ §19 och §35 för stackbudget, exportlokal opkodordning och hopptabeller. Räkna bara lagrade instruktioner. Utelämna oanvända operatorer och tillhörande data och initiering. Behåll befintliga exportalternativ och jämför hela EXE:n med Crinkler, inklusive avkodning och startkod. Välj minsta ljudverifierade kandidat.

Verifiera samtliga 256 operandbyte, båda nolltecknen, positiv ett, värden mellan normaliseringsstegen och upprepade konstanter på olika positioner. Kontrollera stackdjup, strömgränser, bitidentisk stereo-PCM mot referensen inom både Float32 och Extended samt packad storlek med och utan tabell.

### 37.4 – Signalingångar med konstant standardvärde

Avveckla `modin` som deklaration i ny DSP-kod. Använd `in` för både ljud och modulation. Behåll valfria visningsnamn enligt §32. En okopplad `in phasemod;` ger positiv noll. En okopplad `in amplitude = 1;` ger ett. Tillåt även andra konstanta Float32-värden, exempelvis `in offset "Offset" = -0.25;`. Standardvärdet är inget reglage.

Med minst en kabel gäller enbart signalen eller kabelsumman i befintlig ordning, även när resultatet är noll. Återställ standardvärdet när sista kabeln tas bort. Ingen dold multiplikation eller separat plats för modulationsdjup ska följa av en `in`. Använd explicit förstärkning i grafen för justerbart djup. Behåll `param` och `nparam` för redigerbara parametrar.

### 37.5 – Fabriksnoder, editor och äldre patchar

Migrera samtliga berörda fabriksnoder, inklusive Osc/LFO med Phase Mod, Ratio Mod och PWM samt SVF med FM och RM. Använd vanliga signalportar och ta bort diamantmarkeringar och inbyggda djupreglage. Uppdatera nodbibliotek, DSP-hjälp och exempel.

Vid import av äldre låtar, patchar och nodfiler ska tidigare ljud, kabelordning, återkoppling och individuella djup bevaras. För en ansluten äldre `modin` ska motsvarande explicita operation skala den färdiga kabelsumman med det sparade djupet, även vid negativt eller nollställt djup. En okopplad äldre port ska fortsatt ge noll. Bevara egna DSP-ändringar och delade definitioner. Nya låtar använder version 3 och nya patchar och nodfiler version 2. Vid läsning av tidigare stödda låtar version 1–2 och patchar eller nodfiler version 1 ersätts modin med in med samma namn och etikett. Lägg en vanlig förstärkningsnod med signalkabel och bipolär djupkontroll sist i grafen per ansluten äldre modulationsport, i samma scope som mottagaren. Behåll de ursprungliga nodindexen. Omdirigera de befintliga kablarna till förstärkningen och koppla dess utgång till mottagaren. Lägg inte till noder för okopplade portar. Migreringen sker i minnet och sparas först på användarens begäran. Avvisa fall som inte kan konverteras säkert med ett tydligt fel och lämna originalet orört.

### 37.6 – Register och temporär lagring

Planera lagring efter signalernas livslängd. Använd CPU-register i JIT och x87-stacken i exporten när det går. När kapaciteten inte räcker ska kompilatorn kunna lägga levande värden i förallokerade temporärplatser och läsa tillbaka dem. Ett i övrigt giltigt uttryck får inte avvisas enbart för att det behöver fler än åtta samtidiga värden. Kontrollera fysiskt stackdjup även i hjälprutiner och vid hopp enligt §35.

Återanvänd en plats först efter sista användningen på alla möjliga körvägar. Dimensionera efter största samtidiga behov. I exporten får sekventiellt körda röster och patchar dela temporärminne när livslängderna inte överlappar. Isolera samtidiga spelare. Håll återkoppling och beständigt tillstånd åtskilda från temporärminnet. Ingen dynamisk allokering eller låsning i ljudloopen. Bevara heltalsbitar, utvärderingsordning och respektive precisionsläges avrundningar. Spill får inte införa en extra Float32-avrundning i Extended.

### 37.7 – Verifiering av ingångar och temporär lagring

Jämför referens-VM, JIT och export för okopplade ingångar med implicit noll, ett och negativa standardvärden, en kabel, flera kablar vars summa blir noll samt bortkoppling av sista kabeln. Prova äldre patchar med positiva, negativa och nollställda djup, flera instanser och sparning följd av återläsning. Kontrollera ljud och portkopplingar före och efter migrering.

Testa uttryck med sju, åtta, nio och fler samtidiga värden, inklusive nästlade uttryck, villkor, loopar, arrayindex och flera läsare. Kontrollera att temporärplatser återanvänds utan att läcka värden mellan röster eller samples. Jämför bitidentisk PCM mot referensen inom respektive precision, även för värden där en extra avrundning ändrar resultatet. Mät maximal temporärlagring, renderingstid och packad storlek.

### 37.8 – Automatisk exportprecision

Float32 är den enda användarsynliga ljudreferensen. Ta bort manuellt precisionsval i exportdialogen och ordinarie CLI-export. Snabb ASM och `--export-asm` behåller strikt Float32 och kräver inga externa verktyg. Behåll explicit Extended för interna jämförelser av exportvarianter.

Minsta ASM och Minsta EXE i editor och CLI ska automatiskt jämföra strikt Float32 med alternativa avrundningar. Prova x87 med 24-bitars mantissprecision där heltalsreglerna tillåter det, Extended, selektiv avrundning samt lagring av temporärer som Float32 i stället för full x87-precision när sådan lagring förekommer. Begränsa sökningen till distinkta kandidater och bevara ordinarie Float32-sökning, avbrott och reservväg. Ändra inte editorns ljudmotor.

Använd samma strikta Float32-rendering för hela jämförelsen enligt §21. En kandidat får endast publiceras om båda kanalernas PCM är bitidentisk med referensen för hela låten. Ett lyckat bygge eller liten numerisk avvikelse räcker inte. Välj minsta verifierade EXE med Crinkler och spara tillhörande ASM. Verifiera båda format, strikt snabbexport, oförändrat ljud, återbygge, en mindre godkänd kandidat samt avvisning av en mindre kandidat som ändrar ljudet.

## 38 – Gemensam FX-patch med namngivna ingångar

Beslut efter förstudien i §36.3. Ersätt användarens separata FX-lanes med en gemensam FX-graf per låt. Behåll spårlokal Global, Voice, projektminne och pre_sample enligt §36.4. De nya reglerna ersätter tidigare krav på redigerbar lane-lista och val av lane som destination. §38.4 ersätter den valbara Last FX-källan i §10. Avsnitt §36.3 beskriver den tidigare förstudien.

### 38.1 – FX-fliken och startgrafen

FX öppnar låtens gemensamma patch direkt. F4 öppnar samma graf från Tracker eller Instrument utanför textredigering. Upprepat F4 stannar i grafen. F2 från FX återgår till Tracker med valt instrument. Ingen routinglista eller extra öppningsknapp. Behåll patchverktygen och nodbiblioteket. Vid programstart och NEW SONG ska Stereo In vara kopplad direkt till Audio Output, vänster till vänster och höger till höger. Ingen extra Gain-nod. Nya spår använder den förvalda stereoingången. Verifiera att startlåten har ett spår och ett instrument, att FX är separat från instrumentvalet och att ljudet går igenom oförändrat. Flikbyten under uppspelning får inte avbryta transporten eller byta spårets instrument.

### 38.2 – Spårbindningar

Låt en FX-ingång ha ett stabilt ID, ett namn och bredden mono eller stereo. Välj en destination per spår i spårrubrikens meny i Tracker. Visa aktuell bindning och tillgängliga namn med kanalbredd. Flera spår kan välja samma ingång. Två spår med samma instrument ska kunna skickas till olika ingångar. Namnbyte och flytt av en ingång får inte ändra bindningar. Spara och återläs grafen och bindningarna tillsammans med låten. Bindningar hör till spåren och får inte följa med vid byte av instrument.

Reservera ID 0 för standardingången Stereo In. Skapa ytterligare namngivna ingångar enbart i FX-vyn. Använd separata identiteter för varje instans och ge varje kopia ett nytt ID. Redigera ingångens namn oberoende av DSP-typens namn. Vid borttagning av en extra ingång återgår dess spår till standardingången. Nya spår får standardingången och övriga spår behåller sin bindning vid infogning eller borttagning av spår. Avvisa ogiltiga destinationsreferenser och dubbla ID:n vid laddning. Lås ändringar av destination och ingångslayout (ID och kanalbredd) under pågående uppspelning. Tillåt namnbyte. Namn ska vara unika utan hänsyn till skiftläge, mellan 1 och 24 tecken utan kontrolltecken efter trimning. Reservera namnet Stereo In. Fortsätt tillåta vanliga ljudändringar. Reservera FX-patchen så att den inte syns som instrument eller kan väljas eller raderas i instrumentpoolen.

### 38.3 – Ljudväg och export

Bearbeta färdig spårmix efter Last Track och filtrering av icke-ändliga värden. Summera bidrag i spårordning. Konvertera varje spår enligt §35.6 före summering i mottagarens kanalbredd. Ingen extra summering direkt från rösterna. En ingång utan bidrag ger noll. Kör FX-grafen en gång per stereosample även i tystnad för att bevara effektsvansar. Ingen allokering i ljudloopen.

Jämför förhandslyssning, låtuppspelning, VM, JIT och Win32-export för delade instrument, överlappande röster, flera spår till en ingång, asymmetrisk stereo, mono i båda riktningarna, tomma ingångar och tysta svansar. Kontrollera båda kanalerna över blockgränser. Mät packad storlek och renderingstid mot §36.3. Behåll en enkel direkt väg när bara standardingången används.

### 38.4 – Last FX och återkoppling

Last FX läser automatiskt den gemensamma FX-utgångens föregående stereosample i alla spår och i FX-grafen själv. Ingen separat källväljare. Publicera historiken först efter hela grafen så att varje läsare får samma värde, även över en blockgräns. Behåll §10:s begränsning till ±1 och noll för icke-ändliga värden per kanal. Första samplet efter start eller rensning läser noll. Påverka inte ordinarie utgång. Återkoppling inom grafen följer grafens vanliga regler.

### 38.5 – Låtfiler

Avvisa äldre låtar med extra FX-lanes med ett tydligt fel före byte av aktuell låt. Lämna både filen och det öppna arbetet orörda. Behåll äldre låtar med enbart Master. Använd en befintlig Master-patch som gemensam FX-graf och skapa standardkedjan om Master saknar patch. Delning av instrument får inte leda till att en ändring i FX-grafen ändrar instrumentets graf eller instansvärden. Uttrycklig redigering av en projektdelad nodtyp följer fortsatt §29. Kontrollera återläsning, felhantering och export från både editor och CLI.

## 39 – SETTINGS och låtens samplingsfrekvens

### 39.1 – Inställningar per låt

Placera SETTINGS direkt efter DSP. Behåll Play/Stop och övriga flikar tillgängliga utan överlapp vid minsta fönsterbredd. Flytta VOICE MANAGEMENT ON/OFF från Tracker till SETTINGS med bibehållen funktion enligt §12. Lista ljudenhetens namn, dess stödda samplingsfrekvenser i delat läge och öppnad strömfrekvens. Använd samma kapabiliteter i --devices. Visa endast stödda val med enhet. Uppdatera listan när SETTINGS öppnas och inför ny eller öppnad låt. Visa kontinuerliga intervall med gränser och erbjud standardvärden inom intervallet. Om en ansluten enhet saknar läsbara format, visa detta i stället för att erbjuda osäkra val. Utan enhet erbjuds minst 22050, 32000, 44100, 48000 och 96000 Hz för ljudlös redigering och export. Start och NEW SONG använder 48000 Hz om möjligt, annars enhetens standardfrekvens. Utan enhet är standard 48000 Hz. Voice Management är på i ny låt. Visa aktuell låtfrekvens även vid ljudlös drift. Inga synliga tangenttips. Ändringar av dessa två låtinställningar kräver stoppad transport. Behåll val vid flikbyte och sparning. Testa flikbyte, ritning, träffytor, uppspelningslås, filrunda och ny låt.

### 39.2 – En gemensam DSP-frekvens

Låtens valda frekvens styr sequencer, hela förhandslyssningen med tangentbord och MIDI, VM, JIT, projektkod inklusive pre_sample, instrument, FX, export från editor och CLI samt den exporterade spelarens samplingsfrekvens. Använd samma frekvens vid redigering, låtbyte och utan ljudenhet. Bygg om berörda ljudgrafer utanför ljudtråden när frekvensen byts. Vid fel ska tidigare fungerande låt och inställning bevaras. Starta inte låtuppspelning vid bytet. Verifiera DT, tonhöjd, längd och antalet samples i förhandslyssning och export, även när enhetens standardfrekvens är en annan.

### 39.3 – Matchande ljudström utan omsampling

Öppna appens delade ljudström vid exakt låtens frekvens vid start och vid frekvensbyte. Kontrollera stödda konfigurationer för standardutgången och prova bara exakta matchningar. Ändra inte systemets standardformat eller andra programs ljud. Ingen omsampling i Synthen. Om strömmen inte kan öppnas, visa att ljud saknas och behåll låtens frekvens i ljudlös drift och export. Begränsa arbetet per bildruta i ljudlös drift så att extrema frekvenser inte låser gränssnittet. Använd inga allokeringar eller lås i ljudloopen. Förhindra att en gammal ström spelar den nya låtens data med fel frekvens.

Vid öppning av en låt med en frekvens som den anslutna utgången inte stöder, fråga om byte till enhetens standardfrekvens. Visa sparad och föreslagen frekvens. Ja ändrar den öppnade kopian, nej eller stängd dialog avbryter öppningen och lämnar nuvarande låt orörd. Ändra inte källfilen vid öppning. Utan enhet öppnas låten med sin sparade frekvens. CLI-export använder alltid filens frekvens oberoende av datorns ljudenhet. Verifiera stödlistor, byte, avbrott och ljudlös drift.

## 40 – NEW i patchredigeraren

NEW står direkt till vänster om OPEN PATCH i Instrument och FX. Fråga före ändringen. Avbryt lämnar grafen orörd. I Instrument töms aktuell patch på noder och kablar för alla spår som använder den. Behåll patchplats, spårkopplingar och projektets DSP. I FX återställs den gemensamma grafen till Stereo In → Audio Output med båda kanalerna anslutna enligt §38. Återställ vyn efter bekräftad ändring.

## 41 – Implicit minnesadressering och kompaktare patchströmmar

### 41.1 – Implicita arrayadresser

Pröva en alternativ representation av arraylayout i Win32-exporten. För sammanhängande fält härleds nästa start från föregående start och längd. Spara baser vid avbrott och utelämna typinformation som kan härledas entydigt. Återskapa vid behov de ordinarie deskriptorerna en gång vid renderingsstart i spelarens BSS. Behåll indexkontroller, initialisering, giltiga heltal och flyttal, delade layouter, egna minnesområden för röster, spår och FX. Bevara ordinarie representation som reserv vid blandade typer, stora längder, saknade arrayer eller andra fall som inte säkert kan kodas.

### 41.2 – Kompaktare patchströmmar

Pröva att minska lagrade operandbyte i patchströmmar genom att utnyttja upprepade operander, gemensamma baser eller mönster mellan instanser av samma rutin. Återställ i så fall exakt samma logiska värden och ordning vid läsning. En eventuell expansion ska ske före normalisering och utanför sampleloopen. Bevara delade strömmar, opkodordning och instruktionernas gränser enligt §19 och §35, inklusive END och ACTIVE. Om samtliga ACTIVE avslutar var sin ström med ett enda röstvärde kan en specialiserad ACTIVE läsa platsen direkt och även göra END:s retur. Då utelämnas antalsbyten och efterföljande END. Behåll tolkningen av båda nolltecknen, övriga END, normaliserade operander och delade referenser. Ange verkligt lagrade byte och instruktioner i rapporten och välj bort formatet när strömmen inte kan avgränsas säkert. Kontrollera alla bredder, hopp och offsetar. Välj bort kandidater som saknar förutsättningar för säker besparing.

### 41.3 – Kombination och verifiering

Pröva även kombinationen när båda teknikerna är tillämpliga. Begränsa antalet extra kandidater. Inkludera den ursprungliga vägen och delade DSP-kärnor med direkt normalisering när de finns. Samma storlekssökning i editor och CLI enligt §21 och §37.8. Jämför hela EXE inklusive startkod och avkodning med Crinkler. Välj minsta ljudverifierade kandidat och behåll befintlig snabbexport.

Efter varje delsteg mäts lokalt importerad Fluxerator med inställningarna i docs/fluxerator-37.md. Redovisa packade byte, kostnad i BSS, tid och ljudkontroll mot referensen. Utgå från oförändrad låt och 44,1 kHz. Kontrollera byteidentisk stereo-PCM för ny vinnare över hela låten. Testa även små syntetiska fall med flera instanser, återkoppling, återstart, delning och gränsvärden. Låtfiler krävs inte för ordinarie tester.

## 42 – Kompakt x87-kod för återkommande DSP-operationer

Målet är mindre packade Win32-spelare med oförändrat DSP-språk, editor och ljud. Försöken gäller exportören. Håll importerändringar separata så att samma indata används på båda sidor i varje jämförelse. Förstudien finns i [docs/fluxerator-42.md](docs/fluxerator-42.md).

Efter varje delsteg mäts Fluxerator med ordinarie import enligt §41.3 och [inställningarna från fas 37](docs/fluxerator-37.md). Redovisa statiska instruktioner och kodbyte per berörd familj, BSS, packad EXE, byggtid och verifieringstid. Kräv byteidentisk stereo-PCM över hela låten vid 44 100 Hz mot den fasta referensen. Rapportera även försök utan vinst. Ordinarie tester använder syntetiska fall utan externa låtfiler.

### 42.1 – Gemensamma DSP-rutiner

Pröva en gemensam maskinkodsrutin per kompatibel DSP-operation över hela låten. Börja med envelope och jämför därefter oscillator, filter och delay inklusive reverb. Skilj instansvärden från kod. Bevara ordningen för tillståndsändringar, slumpanrop och andra sidoeffekter. Delning ska bygga på DSP-semantik och fungera även för egna noder.

### 42.2 – Enhetlig minneslayout och implicit adressering

Pröva samma relativa layout per nodtyp med implicit bas för parametrar och tillstånd. Dela kod utan att blanda ihop instansers minne. Bevara projektgemensamma värden, feedback, arraygränser, initialisering och återstart. Räkna även kostnaden för utfyllnad, BSS och avkodning.

### 42.3 – Signalrouting på x87-stacken

Pröva att föra signaler direkt mellan rutiner på FPU-stacken enligt §35. Kontrollera stackdjup även i hjälpanrop och vid alla grenar och loopar. Använd temporärlagring vid behov. Verifiera förgreningar, flera konsumenter och återkoppling.

### 42.4 – Färre explicita avrundningar

Pröva att behålla mellanresultat på stacken över gränser där exportören annars lagrar och läser tillbaka float32. Bevara nödvändiga avrundningar. Testa även värden nära jämförelsegränser och långa återkopplingsförlopp. Kassera varje kandidat som ändrar PCM.

### 42.5 – Specialisering och verifierat storleksval

Jämför delade, specialiserade och kombinerade varianter med samma Crinkler-inställningar. Välj specialisering endast när den minskar hela den verifierade EXE-filen. Behåll befintlig export som reserv och snabbexporten tillgänglig.

## 43 – Crinkler-medveten export

Långsiktigt mål är att exportera Fluxerator.json så nära originalets packade storlek som möjligt (historiskt 2 603 byte). 4 096 byte är ett delmål. Fasens resultat är en verifierad experimentell exportväg och uppmätt skillnad, även vid negativt utfall. Behåll ordinarie export oförändrad. Ingen låtspecifik kod.

### 43.1 – Crinklers algoritm
Dokumentera källversion, kontexter, vikter, räknare, kodning, hashning, ordning och lägen.

### 43.2 – Originalets arkitektur
Jämför 4klangs data, återanvändning och spelare med Synthen. Redovisa skillnader i mätunderlag.

### 43.3 – Kostnadsmodell
Implementera en deterministisk Rust-modell som uppskattar bitkostnad från binära byte med INSTANT-kontexter. Varje sektion börjar med tomma räknare och nollhistorik utan startbit. Använd idealkostnad −log₂(p), basvikt 10 per utfall och de elva maskerna med viktexponenter 0, 0, 1, 2, 2, 2, 2, 2, 3, 3, 7. Fyrdubbla en modells bidrag om något utfall ännu har räknare noll. Mät tid, fel och rangordning mot verkliga byggen. Redovisa approximationer. Modellen får aldrig ensam avgöra vinnaren.

### 43.4 – Arkitektur
Utvärdera alternativa representationer utan krav på befintlig dispatch. Motivera experimentets val och gränser.

### 43.5 – Experimentell exportör
Bygg en separat generell exportväg för låtar från Synthen. Tillåt återbruk av befintligt mellanformat och kod. Prova flera representationer, bevara originalet som reserv och avvisa inkompatibla indata tydligt.

### 43.6 – Jämförelse
Mät hel EXE med samma inställningar, full stereo-PCM och renderingstid mot befintlig export för Fluxerator och en mindre låt. Bara mindre kandidater med bitidentisk PCM får ersätta referensen i experimentet. Dokumentera reproduktion och kvarstående avstånd.

## 44 – Gemensamma parametriserade DSP-rutiner med implicit adressering

Pröva en separat exportväg på Synthens genererade Win32-ASM. Den ska fungera utan kunskap om låt, nodnamn eller antal tappar. Behåll ordinarie export och föregående vinnare som referenser.

### 44.1 – Implicit arbetsbas
Bind en gemensam arbetsadress en gång per anrop till en delad DSP-rutin. Härled varje relativ operand från basen. Bevara fristående adresser, register, flaggor, stackbalans, arraygränser, anropskonvention och samtliga x87-operationer med samma avrundning och ordning. Avstå vid okända beroenden.

### 44.2 – Stegvisa parametrar
Ersätt upprepade anrop till samma rutin med en räknad loop när argument och förberedande laddningar följer bevisade steg. Bevara varje instans och dess exakta literalvärden. Avbryt följden vid avvikande steg eller kontrollflöde. Lämna osäkra och korta följder oförändrade.

### 44.3 – Storlek och ljud
Jämför separat och kombinerat mot fas 43 med samma Crinkler-inställningar på Fluxerator och Beacon. Mät kod, data, EXE och renderingstid. Behåll referensen vid utebliven vinst eller avvikande fullständig stereo-PCM. Redovisa vilka låtar och kodformer som täcks.

## 45 – Representation av DSP-operationer vid export

Undersök vilken uppdelning av DSP-arbetet i operationer som ger minst färdig Win32-EXE med Crinkler. Det långsiktiga målet är att komma nära originalets packade storlek för Fluxerator.json enligt §43. Behåll ordinarie export och tidigare verifierade vinnare som referenser. Försöken ska vara generella och får inte bero på låtnamn, nodnamn eller igenkänning av en viss låt.

### 45.1 – Kartlägg kostnaden för DSP
Utgå från [mätningen i fas 44](docs/dsp-44.md). Identifiera vilka DSP-rutiner och återkommande beräkningar som står för störst packad kostnad. Skilj antalet förekomster i den genererade koden från antalet anrop under rendering. Redovisa vad som redan delas enligt §23–24, §35 och §42–44. Ta fram en hypotes för vilka instruktioner, adresser och parametrar som kan utelämnas om operationsgränserna flyttas.

### 45.2 – Jämför operationsgränser
Utgå från samma typade DSP-beräkning före x87-kodgenerering. Jämför befintlig export med små generella operationer och med sammansatta operationer som utför en återkommande beräkning i en delad rutin. Pröva en blandning där ovanliga beräkningar kan ligga kvar som direktkod. Beskriv för varje alternativ hur spelaren hittar nästa operation, läser parametrar och adresserar tillstånd. Valet av interpreter, direktkod eller kombination är öppet.

### 45.3 – Separat prototyp och korrekthet
Bygg en experimentell exportväg för de beräkningar som prioriterats i §45.1. Definiera indata, resultat, stackdjup, precision och sidoeffekter för varje ny operation. Bevara ordning, nödvändiga avrundningar, röst- och projektminne, återkoppling, slumpföljd och arraygränser. Använd befintlig kod när motsvarigheten inte kan visas. Kontrollera även gränsen mellan nya operationer och befintlig kod med små fristående testfall.

### 45.4 – Verifiera och välj representation
Jämför Fluxerator och Beacon med samma indata, värd och Crinkler-inställningar som respektive referens. Redovisa täckning, kod, data, arbetsminne, hela EXE-filens storlek och upprepade isolerade renderingstider. Räkna in avkodare, hopptabeller, extra anrop och parameterströmmar. Kostnadsmodellen i §43 får prioritera försök. Endast en faktiskt mindre EXE med bitidentisk fullständig stereo-PCM och godkänd upprepad rendering får vinna. Behåll referensen vid lika storlek, utebliven vinst eller avvikande ljud. Dokumentera även negativa resultat och kvarstående avstånd till originalet.

## 46 – Automatisk optimering av Crinkler och COFF-sektioner

Utgå från [förstudien](docs/coff-sektioner.md). Utöka den gemensamma packaren för Minsta ASM och Minsta EXE i editor och CLI. Snabb ASM ska vara oförändrad. De fasta flaggorna i §7 och §21.4 gäller fortsatt grundjämförelsen och filer utan länkmetadata. Följande avgränsade jämförelse får variera inställningarna.

### 46.1 – Säkra sektionsgränser
Pröva original, uppdelade data, uppdelad kod och kombinationen när de är tillämpliga. Dela endast hela självständiga tabeller och DSP-rutiner vid kända gränser utan genomfall. Behåll relativa patchadresser, literalpoolens inbördes avstånd, lokala etiketter, fortsättningar och BSS-layout. Hoppa över osäkra gränser. Ingen låtspecifik kod.

### 46.2 – Begränsad länksökning
Utgå från de minsta packade grundkandidaterna och behåll också en kandidat utan experimentell precision eller borttagen avrundning när sådan finns. Pröva automatiskt INSTANT, FAST och SLOW, HASHSIZE 4, 48 och 64 MB samt ORDERTRIES 0, 100 och 1 000 i ett deterministiskt urval med HASHTRIES 1. Inkludera FAST 64 MB med 1 000 försök för alla tillämpliga sektionslayouter på den valda ordinarie kandidaten. Begränsa denna del till högst 48 extra byggen per jobb, även vid stor inliningbudget. Den ingår i grundsökningen och får inte förbruka den separata extrabudgeten. Ingen uttömmande sökning krävs.

### 46.3 – Verifiering, publicering och återbygge
Behåll samtliga grundbyggen och följ §21.5–6 för sortering, full PCM, avbrott och säker publicering. Packa innan ljudkontrollen. Olika länkval får inte dela byggresultat. Använd kandidatens flaggor även för den packade testvärden. Behåll tidigare vinnare vid lika storlek. En underkänd kandidat får inte hindra nästa. Redovisa vinnande layout, exakta länkflaggor, EXE-storlek och PE-fältet SizeOfImage i packningsrapporten. Spara värdval och länkval med vinnande ASM så att både Rust och tools/build-song.ps1 med samma verktyg kan återskapa EXE-filen. Tillåt endast specificerade värden i länkmetadata. Äldre ASM utan metadata ska fungera som tidigare.

### 46.4 – Mätning
Mät Fluxerator och Beacon med samma indata som förstudien och verifiera återbygge, minneskostnad och bitidentisk stereo-PCM. Skilj resultaten för sparad ASM från en ny sökning från projektfil. Dokumentera sökstrategi, tid, antal byggen och begränsningar.

## 47 – Integrerad DSP-optimering från projektfil

### 47.1 – Generera alternativ
I Minsta ASM och Minsta EXE i F6 och CLI ska packaren kunna utgå från den ordinarie kandidaten i §46.2 och tillämpa opkodomnumrering enligt §43, följt av stegvisa parametrar och implicit arbetsbas enligt §44. Pröva även omnumrering för sig och DSP-kombinationen utan omnumrering. Behåll END, operandbyte, opkodalias och hopptabellens koppling till respektive rutin. Hoppa över osäkra eller okända former och deduplicera identiska resultat. Respektera avbrott även under modellens parbyten. Ingen låtspecifik logik, sparad ASM eller extern generator får krävas. Snabb ASM ska förbli oförändrad.

### 47.2 – Packa och verifiera
Behåll alla försök från §46 och dess tak om 48 extra byggen inklusive de nya. Prova FAST 64 MB med 1 000 ordningsförsök på tillämpliga layouter för den kombinerade kandidaten. Inga avdrag från extrabudgeten. Följ §46.3 för ljudkontroll, rangordning, publicering och återbygge.

### 47.3 – Mätning
Mät från Fluxerator.json och Beacon.json med budget 0. Jämför med både projekt- och ASM-resultaten i §46, med 5 788 byte som mål för Fluxerator. Dokumentera storlek, minne, tid, antal byggen, full stereo-PCM och återbygge. Redovisa även utebliven vinst.

## 48 – En nodtyp per 4klang-rutin vid import

### 48.1 – Delade definitioner
För den stödda delmängden i §23.1 ska alla anrop av samma 4klang-rutin i hela låten, även FX, dela en redigerbar projekttyp enligt §29 med samma namn, DSP-kod, portordning och reglage. Behåll separata instansvärden, kablar och tillstånd. Använd parametrar för vågform, filterläge, stackoperation, modulationstidpunkt och övriga skillnader. Ren stackomkoppling med XCH får fortsatt lösas med kablar. Skapa bara typer för använda rutiner. För Fluxerator förväntas ENV, VCO, VCF, DLL, FOP, FST, FSTG, FLD, PAN, ACC och OUT. Inga specialtyper för ett visst ljud, instrument, FX, tapplängd eller kombination av reglage.

### 48.2 – Delay och ljud
Använd en DLL-definition för enkel delay och åttatapparsreverb. Läs längderna via 4klangs startindex och antal, bevara varje längd i samples och använd en loop med separat minne, index och dämpning per tapp. Bevara ordning, omslag, modulering, DC-filter och svansar enligt tidigare Synthen-import. Bevara även ENV-aktivitet, global modulation, feedback, brusets slumpföljd, FX och mönster. Utöka inte stödet till okända operationsformat genom tyst ersättning.

### 48.3 – Verifiering
Verifiera gemensamma definitioner och separata instansvärden med syntetiska importprov. Importera den lokala Fluxerator-exporten till en ny fil med bevarade namn och färger. Kontrollera återläsning, Win32-export, full bitidentisk stereo-PCM mot tidigare Synthen-import och packad storlek med samma inställningar som §47. Mät storleken oavsett om den ökar eller minskar. Behåll föregående projekt och publicera ingen låtdata i Git.

## 49 – Delad delaytabell och kontroll mot 4klang

### 49.1 – Konstantarrayer i Project DSP
Tillåt skrivskyddade deklarationer som `const uint16 delayTimes[] = {0, 1116, 59684};` i Project Code. Härled längden från en icke-tom lista med heltal 0…65535. Begränsa tabellerna till totalt 1024 element per projekt. Bevara befintliga int-beräkningar och indexregler i §6, även i projektfunktioner, VM, JIT och export. Avvisa skrivning, namnkonflikt i samma namnrymd och ogiltiga värden. Exportera använd tabell en gång som dw i initierad data, läs utan teckenutökning och utan kopia till nodens eller spelarens skrivbara minne.

### 49.2 – 4K DLL
Ersätt §48:s individuella längdreglage med heltalsparametrarna delay och count. Importera originalets gemensamma 16-bitarstabell i Project DSP, läs delayTimes[delay + k] i DLL-loopen och behåll separata buffertområden. Bevara säkra gränser även efter redigering. Inga upprepade längdlistor i patchströmmen. Behåll §48:s delning och övriga reglage.

### 49.3 – Kontroll
Jämför använda rutiner och flaggor med lokal 4klang.asm och 4klang.inc, inklusive ENV, FOP och DLL. Följ originalets operationer så långt §23 och §48 medger och dokumentera skillnader. Verifiera med syntetiska tester, ny lokal import, full stereo-PCM mot §48, granskning av ASM och samma packningsmätning som §48. Ingen låtdata i Git.

### 49.4 – Närmare originalets rutiner
Verifiera först tabelländringen isolerat mot §48 med bitidentisk PCM. För nya importer av Fluxerator har överensstämmelse med dess aktiva 4klang-rutiner företräde framför §23:s och §48:s ljudreferens där de skiljer sig. Ändra inga befintliga projekt. Håll ENV i sustain efter decay, tillåt release under pågående attack eller decay och låt primär ENV avgöra när tonen slutar efter det aktuella samplet. Därefter ger ENV och VCO noll, VCF släpper igenom sin insignal och DLL får klinga ut. Behåll FOP:s stackordning och LOADNOTE under sista aktiva samplet. Använd originalets tonhöjdsfaktor, gemensamma brusgenerator med frö 1, multiplikation med 16007 och signerad division med −2147483648, samt OUT med gain och aux normaliserade med 128 och klippning av slutmixen till ±1. Bevara Synthens radtid, DSP-precision och säker arrayåtkomst. Jämför den färdiga packningen bitvis med den nya importens egen referensexport. Redovisa skillnader mot originalet.

## 50 – Förstudie av Synthens nodoperander

Utgå från §49:s verifierade Synthen-export. Redovisa de faktiska operandbyten per anrop, hur de uppstår och vilka värden som kan härledas ur andra. Prova komprimering av operanddata och delning av kod på isolerade mätkopior. Jämför råstorlek, fullständig packad EXE med samma länkval och hela stereo-PCM mot §49 för bästa försök. Skilj mätresultat från förslag till generell optimering. Ändra varken standardexporten, låtens DSP eller redigeringsformat i förstudien. Publicera ingen låtdata.

## 51 – Generell optimering av Synthens nodoperander

### 51.1 – Kandidater och säkerhet
Pröva §50:s optimeringar från projektfil i den gemensamma packningen för Minsta ASM och Minsta EXE i F6 och CLI. Bevara ordinarie kandidater, Snabb ASM, redigeringsformat och DSP. Inga namn, låtdata, fasta nodtyper eller förutbestämda patchlayouter får styra optimeringen. Hoppa över oproverade fall. Behåll storleksval, deduplicering, avbrott, återbygge och full bitidentisk stereo-PCM enligt §21 och §46–47. Behåll det befintliga länktaket för den ordinarie sökningen. Tillåt dessutom högst åtta extra länkförsök för operandkandidaternas bästa grundbygge. Ingen extrabudget ska krävas.

### 51.2 – Kompakta kolumner
Återanvänd samma indata och relativa adresser när relationen gäller för alla instanser. Pröva exakt byteåtergivning av normaliserade Float32-kolumner inklusive +1, komplement samt kvadrater och fjärdepotenser med gemensam tvåpotensskala. Bevisa varje bitmönster inklusive tecknet på noll. Bevara x87-stackdjup, nödvändiga Float32-avrundningar och register. Behåll full lagring om ingen säker kortform finns.

### 51.3 – Delade loopar och heltal
Underlätta gemensam kod för loopar genom att eliminera överskrivna privata lokala tilldelningar när inget hinner läsa det gamla värdet. Bevara styrflöde, synligt tillstånd och sidoeffekter. Pröva direkt heltalskod för säkra indexuttryck och gränskontroller med bibehållna indexregler, heltalsomslag och stackeffekter.

### 51.4 – Stegad arraybas
Ersätt arraybeskrivningar med startposition per sektion och fast förflyttning för bevisat likadana arraygrupper i körordning. Bevisa typ, storlek, bas, alla användningar och steg i varje berörd patch. Behåll separata tillstånd, gränskontroller och korrekt återställning per patchkörning. Vid osäkerhet ska ordinarie adressering fungera.

### 51.5 – Kontroll
Testa syntetiska träffar och avvisade fall. Mät från Fluxerator-49.json och Beacon.json med budget 0, verifiera PCM och återbyggd EXE, redovisa operandstorlek, antal byggen, tid, packad storlek och skillnader mot §49 och förstudien §50. Publicera ingen låtdata.

## 52 – En genererad rutin per DSP-definition

### 52.1 – Definition och räckvidd
Alla vägar för x87-export av låtar ska generera en enda DSP-implementation per använd noddefinition i hela låten, inklusive instrument, spårlokal Global, FX och egen kod. Detta ersätter tidigare tillåtelse att välja mellan instansspecialiserade kodvägar inom samma opkod. Använd projektets typ-ID där det finns och normaliserad definition enligt §5 och §29 annars. Bevara Make Unique. Ingen regel får bero på nodnamn, viss DSP eller låt.

### 52.2 – Gemensam specialisering
Analysera alla exporterade instanser av definitionen innan DSP-koden specialiseras. Behåll unionen av funktionalitet som behövs. Vik gemensamma värden, ta bort gemensamt döda grenar och använd instansoperander för variation. För en faktor på en signal ska genomgående noll ge noll där det är säkert, ett ge signalen, en annan gemensam faktor ge en konstant och olika faktorer ge samma beräkning med instansvärdet. Bevara exakt normalisering, typer, synliga sidoeffekter inklusive slumpsekvens och nödvändiga avrundningar. Behåll endast valbara alternativ som kan användas när detta kan bevisas.

### 52.3 – Kod och bindningar
En gemensam ingång som väljer mellan duplicerade kodsvansar uppfyller inte kravet. Villkor från DSP-programmet får finnas i den gemensamma rutinen. Kablar, ingångssummor, standardvärden, utgångsanvändning och minnesadresser får variera genom bindningar och separata routingoperationer. Bevara instansers separata tillstånd, återkoppling, exekveringsordning och stackbudget. Ingen reservväg får skapa instansspecialiserade kopior av samma definition.

### 52.4 – Verifiering
Testa egna definitioner över patchgränser, gemensamma och varierande parametrar, olika inkopplingar, villkor och sidoeffekter. Kontrollera genererad kod och fullständig bitidentisk stereo-PCM mot tidigare Float32-referens för Fluxerator och Beacon. Mät NASM Win32 utan Crinkler, värd eller BSS. Särredovisa instruktionsbyte och initialiserade data inklusive data i kodsektioner mot §51 och originalets 4klang. Publicera ingen låtdata.

## 53 – Fast relativ minneslayout per DSP-definition

### 53.1 – Instansens arbetsminne
Samla privata skalärer och signalutgångar i en gemensam relativ ordning för instanser av samma definition vid x87-export. Bestäm ordningen över hela låten. Bevara separata värden per instans, röst och patch. Varken namn, inbyggd nodtyp eller låtinnehåll får hårdkodas. Behåll §52:s enda implementation per definition.

### 53.2 – Adressering och säkerhet
Använd en gemensam arbetsbas och fasta relativa offset för samhörande platser när det sparar individuella adressoperander. Utelämna basoperand för fasta adresser. Externa signaler och varierande kabeldragning får ha egna bindningar. Behåll korrekta adresser vid summering, återkoppling, Global, ACTIVE, loopräknare och stacklänkar. Flytta initialvärden bitexakt med rätt plats. Bevara arraygränser, projektminne och 8-bitars slotgräns. Använd säker direkt adressering där en relation inte kan bevisas. Ingen förändring av DSP-källkod, låtformat eller förhandslyssning.

### 53.3 – Verifiering
Prova egna definitioner i flera instanser och patchar med olika inkopplingar, tillstånd och initialvärden. Verifiera genererade adresser, antal rutiner och bitidentisk stereo-PCM mot §52 för Fluxerator och Beacon. Mät utan Crinkler enligt §52.4. Redovisa instruktionsbyte, data, patchström, adressoperander och BSS. Visa minskad mängd adressoperander och mindre sammanlagd kod och data för Fluxerators jämförelsevariant. Publicera ingen låtdata.

## 54 – Stackbaserad signaltransport och destinationsstyrd modulation

### 54.1 – Anrop och retur
Generera en x87-interpreter med indirekt CALL via opkodtabell och RET från nodrutiner. Returadressen hör till CPU-stacken. Bevara x87-stackens värden över anrop. Använd exportens faktiska OP_END och mappning enligt §19 och §35.7 även vid frekvenssortering och Global-gräns.

### 54.2 – Relativ hopptabell
Pröva både absoluta adresser och 16-bitars relativa offset från tabellbasen. Använd den korta tabellen bara när offset ryms. Behåll fungerande bred dispatch för större program och utökade opkoder.

### 54.3 – Separata strömmar
Generera en variant med separat opkodström och operandström, med egna läspositioner. Bevara startadresser, slutmarkörer, normalisering och variabla operandlängder. Pröva delning av identiska opkodföljder med skilda parametrar. Behåll sammanflätad variant för jämförelse och säker reservväg. Gör nya varianter tillgängliga i den ordinarie variantgenereringen.

### 54.4 – Gemensamt stackkontrakt
Prioritera direkt signaltransport på x87-stacken enligt §35.2–6. Samordna kontrakt över hela definitionen enligt §52. Vid olika kabeldragning ska en konflikt inte i onödan slå ut oberoende stacklänkar. Verifiera bland annat två producenter följda av multiplikation och vidare bearbetning utan signaladresser där precision och stackbudget tillåter det.

### 54.5 – Destinationsstyrd modulation
Låt exportören välja säker skrivning till mottagarens relativa arbetsminne enligt §53 när det sparar adressoperander. Bevara läsordning, standardvärden, återkoppling, flera läsare, summering, Global och ACTIVE. Använd vanliga minnesbindningar där säkerhet eller vinst inte kan visas. Ingen särskild porttyp, nodlista eller ändring av DSP-källkod, låtformat eller förhandslyssning.

### 54.6 – Verifiering
Testa med egna definitioner, olika instanser och opkodordningar. Kontrollera adresser, stackbalans, en rutin per definition samt full bitidentisk stereo mot §53 för Fluxerator och Beacon. Mät storlek enligt §52.4 utan Crinkler, redovisa patchdata, stacklänkar och renderingstid och jämför varianternas kostnader. Publicera ingen låtdata.

## 55 – Flervalsvillkor och kompakta selektorer

### 55.1 – switch, case och default
Tillåt `switch uttryck { case 0 { ... } case 1 { ... } default { ... } }` som DSP-sats enligt §6. Uttrycket har typen int och beräknas en gång. Minst ett case krävs med unikt signerat heltalsvärde. Ett valfritt default står sist. Kör endast matchande block eller default om inget matchar. Utan träff eller default görs inget mer. Inget genomfall eller break behövs. Stöd nästling, bevara befintlig giltig DSP och uppdatera svensk hjälp. Samma beteende i VM, JIT och export.

### 55.2 – Befintliga villkor
Identifiera motsvarande flervalsmönster även i befintliga if-satser utan ändring av källan. Bevara ordning, sidoeffekter och grenar med gemensamma beräkningar mellan testerna. Sammanför bara tester där relationen kan bevisas.

### 55.3 – Gemensam selektor
Använd en gemensam instansoperand för statiska alternativ i samma rutin när en byte räcker. Återanvänd samma val i flera jämförelser. Stöd en kompakt omkodning med samma utfall över samtliga instanser. Behåll §52:s enda implementation per definition och undvik hårdkodade nodtyper.

### 55.4 – Direkt villkorskod
Testa kända heltals- och booleska val direkt med CPU-instruktioner i x87-exporten. Undvik att skapa flyttal för dessa grenval. Välj mellan test, jämförelse och hopp efter förutsättningarna. Pröva relativ hopptabell för täta flerval och redovisa kostnaden. Behåll säker generell kod när optimering inte är tillämplig.

### 55.5 – Bitpackning
Packa oberoende statiska booleska grenvillkor i gemensamma byte när det sparar operander. Dela upp större grupper säkert. Bevara heltalsbredd, flyttalssemantik och andra användningar av samma värden.

### 55.6 – Specialisering
Vik gemensamma val och ta bort alternativ som bevisligen är oanvända för samtliga exporterade instanser enligt §52. Bevara dynamiska val, slumpsekvens, tillstånd, stackkontrakt och precision. Ingen ändring av låtformat.

### 55.7 – Verifiering
Prova egna definitioner, gamla if-satser och nya switch-satser, flera patchar, dynamiska och fasta val, felhantering och sidoeffekter. Verifiera genererade operander, grenval, bitidentisk stereo mot §54 för Fluxerator och Beacon samt kod och data utan Crinkler enligt §52.4. Särredovisa VCO och FOP. Publicera ingen låtdata.

## 56 – Signaltransport genom villkor

### 56.1 – Nåbarhet per instans
Analysera vilka instruktioner varje instans kan nå i den gemensamma nodrutinen efter specialisering. Följ bevisat statiska grenval. Behåll alla möjliga vägar vid dynamiska villkor, alternativa ingångar och loopar. Bevara ordning, sidoeffekter och befintligt DSP- och låtformat.

### 56.2 – Delade adressoperander
Utnyttja att en signaladress bara behöver vara korrekt i de instanser som kan nå läsningen eller skrivningen. Använd fasta adresser där det går och låt kompatibla bindningar dela operandbyte. Bevara relativa baser när de sparar plats, giltiga adresser på alla körda vägar, konstant operandlängd per rutin och §52:s enda kodrutin per definition. Optimeringen ska vara generell och oberoende av nodnamn och låt.

### 56.3 – Stack genom statiska grenar
Tillåt direkt signalöverföring mellan noder på x87-stacken när en statiskt vald gren konsumerar signalen. Olika grenar får förbruka olika antal signaler. Alla instanser som kan nå samma instruktion måste vara överens om dess stackoperation. Verifiera djup, ordning, hjälprutiner, avrundning och balans på varje genomförbar väg enligt §35 och §54. Behåll minnesvägen vid osäkerhet eller konflikt. Skydda återkoppling, flera läsare, ACTIVE, Global, loopar och precision. Bevara oberoende säkra länkar.

### 56.4 – Verifiering
Prova egna definitioner i flera instanser med olika antal lästa signaler, dynamiska val, osäkra länkar och skilda bindningar. Verifiera genererade operander, gemensam rutin, stackbalans och Win32-ljud. Jämför komplett stereo bitidentiskt mot §55 för Fluxerator och Beacon. Mät utan Crinkler enligt §52.4. Redovisa kod, data, patchdata, BSS, stacklänkar och FOP:s adressbyte. Visa färre adressbyte för FOP och mindre sammanlagd kod och data i Fluxerators jämförelsevariant. Publicera ingen låtdata.

## 57 – Stacklänkar i instrument

### 57.1 – Kartläggning
Redovisa hur många signaler som kan länkas lokalt före samordning och hur många som återstår efter den. Identifiera konkreta hinder i instrumenten och skilj dem från FX. Använd en reproducerbar analys som inte ändrar låten eller den genererade spelarens beteende.

### 57.2 – Olästa skrivningar
Ta bort rena konstantskrivningar till lokala platser när värdet i varje instans som når skrivningen antingen aldrig läses eller säkert skrivs över före läsning. Skydda återkoppling över samplegränser, ACTIVE, Global, dynamiska val, loopar och sidoeffekter. Behåll osäkra skrivningar. Låt frigjorda platser utgå ur minneslayouten.

### 57.3 – Samordnade signalvägar
Förbättra x87-planeringen så att lokala skillnader i inkoppling eller stackordning kan hanteras utan att alla användbara instrumentlänkar försvinner. Tillåt separata generella routingoperationer enligt §52.3 när det hjälper. Behåll en rutin per definition och bevara ordning, precision, stackbudget, minne och tillstånd enligt §35, §52 och §56. Behåll säker minnesväg. Ändra inte editorn, låtformatet eller DSP-källorna. Inga regler får bero på nodnamn eller låt.

### 57.4 – Verifiering
Prova egna definitioner över patchgränser, olika inkopplingar, olästa och överskrivna värden, återkoppling och skyddade signaler. Verifiera genererade bindningar och Win32-ljud. Visa stacktransport i instrument samt minskad sammanlagd kod och data i Fluxerators jämförelsevariant. Redovisa instruktionsbyte, data, patchdata, BSS och länkar för Fluxerator och Beacon utan Crinkler enligt §52.4. Jämför komplett stereo bitidentiskt mot §56. Publicera ingen låtdata.

## 58 – Stackbaserad signal-IR för export

### 58.1 – Anrop och kontrakt
Inför en separat mellanrepresentation för x87-exportens signaltransport före fysisk minneslayout. Beskriv patchen som ordnade anrop med signalidentiteter, ordnade stackingångar och stackutgångar, kvarvarande minnesbehov och största stackbelastning. Bestäm kontrakt för hela definitionen oberoende av enskilda kabeldragningar. Statiskt valda DSP-grenar får ha olika kontrakt enligt §56. En given gren har samma kontrakt i alla anrop som använder den. Behåll en enda genererad nodrutin enligt §52. Inga undantag efter nodnamn eller låt.

### 58.2 – Stackplanering och routing
Utgå från stacken för signaler med säkra kontrakt. Planera signalernas livslängd och låt anroparen anpassa ordningen med generella operationer för kopiering, utbyte, laddning och lagring. Generera bara de operationer som behövs. En avvikande inkoppling ska kunna lösas med routing vid anropet utan att tvinga övriga anrop till samma minnesläsning. En rak kedja med två källor och en binär operation ska fungera utan signaladresser. Bevara ordningen vid subtraktion, flera läsare, summor och återkoppling. Behåll nödvändiga minnesplatser för tillstånd, modulation, ACTIVE och Global.

### 58.3 – Säker sänkning
Verifiera signalordning, stackbalans och högst åtta x87-platser inklusive temporärer och hjälprutiner enligt §35. Avsluta Global, Voice och FX med tom signalstack. Använd minne när det behövs för djup, livslängd eller osäkra grenar. Bevara sidoeffekter och Float32-avrundning. Behåll säker tidigare exportväg för fall som inte kan styrkas och för Extended. Ändra inte editorn, låtformat, DSP-källor eller förhandslyssning.

### 58.4 – Export och verifiering
Gör stack-IR tillgänglig som egen Float32-variant i ordinarie variantexport med opkodordningar och relativ CALL-tabell. Behåll §57 som jämförelse och redovisa om en reservväg används. Verifiera med egna definitioner över patchgränser, olika inkopplingar, dubblering, omvänd operandordning, återkoppling, skyddade signaler och stackgräns. Mät kod, data, patchdata, BSS, routing och stacklänkar utan Crinkler enligt §52.4. Jämför komplett stereo bitidentiskt mot §57 för Fluxerator och Beacon. Visa att stack-IR verkligen används för båda låtarna och att fler signaler går via stacken i Fluxerators instrument. Redovisa även kostnaden om den nya kandidaten blir större. Publicera ingen låtdata.

## 59 – Kostnad för stackrouting

Spåra STORE, LOAD och EXCHANGE i §58 till berörda anrop och definitioner före fysisk minneslayout. Skilj skyddad lagring och minnesläsare från spill på grund av stackdjup. Mät hur kod, data, patchdata och stacklänkar ändras när ett kontrakt i taget går via minne för alla instanser. Använd samma relativa CALL-layout och opkodordning, kontrollera även kombinationer där kostnaderna samverkar. Stäm av mot faktisk ASM för Fluxerator och använd Beacon som kontroll. Jämför komplett stereo mot §58 för den mest lovande prövade kombinationen innan den rekommenderas. Detta är en mätfas utan ändring av ordinarie export, utan Crinkler och utan publicerad låtdata.

## 60 – Instruktionskostnad per DSP-rutin

Jämför samtliga elva noddefinitioner i Fluxerators §59-prov med motsvarande rutiner i originalets 4klang med USE_SECTIONS. Kontrollera även ordinarie §58. Avkoda maskinkoden enligt §52.4 och fördela samtliga instruktionsbyte på noder, hjälpkod, routing och övrig spelare utan dubbelräkning. Redovisa instruktionsantal och byte per rutin, förklara de största skillnaderna med konkreta instruktionsföljder och skilj skillnader i funktion från möjliga optimeringar. Ingen ändring av exporten, ingen packning eller publicering av låtdata.

## 61 – Kompakt x87-kod för stack-IR

### 61.1 – Parameterbas
Erbjud en separat Float32-kandidat `stack-compact` vid variantexport av aktiv stack-IR enligt §58. Återanvänd adressberäkningen för flera normaliserade parametrar inom samma nodanrop när det är säkert och kortare. Bevara den signerade spegelns värden, register, operandposition och skilda instansvärden även vid hopp, hjälpanrop och skilda strömmar. Behåll tidigare läsning där besparingen eller säkerheten inte kan styrkas.

### 61.2 – Heltalskod
Använd x86-heltalsregister för säkert identifierade heltalsuttryck med minnesoperander, däribland addition, subtraktion och multiplikation med omslag till 32 bitar. Bevara operandordning, arraygränser, index och återkoppling. Låt osäkra fall och division behålla sin semantik.

### 61.3 – Jämförelser och villkor
Sänk säkra heltalsjämförelser följda av grenar direkt till flaggor och hopp med rätt tecken och operandordning. Förenkla säkra nolltester. Bevara beteendet för flyttal, NaN, negativa tal och båda tecknen på noll. Bevara sidoeffekter och hoppmål.

### 61.4 – Avrundning
Eliminera bevisat överflödiga Float32-avrundningar, bland annat när samma värde direkt lagras i Float32-minne. Behåll nödvändiga mellanavrundningar före vidare beräkningar. Ingen förflyttning över möjliga hoppmål eller sidoeffekter. Bevara stackbalans, temporärer och §35:s djupgräns.

### 61.5 – Integration och verifiering
Optimeringarna ska vara generella och behålla en rutin per definition. Behåll §58 som oförändrad referens, med samma val av opkodordningar och tillämpliga CALL-layouter även för kandidaten. Ändra inte snabbexport, Extended, editorn, låtarna eller packningen. Verifiera med egna definitioner, randvärden, osäkra fall och Win32-rendering. Mät kod, data, instruktioner och påverkan per optimering utan Crinkler enligt §60. Jämför hela stereorenderingen av Fluxerator och Beacon bitidentiskt mot §58 för grundlayouten och tillämpliga relativa layouter. Publicera ingen låtdata.

## 62 – Avrundning i DSP

### 62.1 – Funktioner
`round(x)` ger en signerad 32-bitars int med närmaste heltal och jämnt resultat vid exakt halva, även för negativa tal. Heltalsargument behålls exakt. För NaN, oändligheter och avrundade resultat utanför i32 används x87:s heltalsresultat vid maskerad ogiltig konvertering, −2³¹. `ceil(x)` ger float avrundad mot positiv oändlighet och motsvarar `-floor(-x)`, inklusive tecknet på noll. Behåll `floor` och trunkerande, mättande `int` enligt §6. Bevara befintliga egna funktioner och dokumentera avrundningsreglerna i DSP-hjälpen.

### 62.2 – Motorer och export
Stöd båda funktionerna i typning, konstantvikning, VM, JIT, stackspelare och x87. Använd närmaste jämna i Win32. Skriv direkt till säker efterföljande heltalslagring med FISTP när originalet förbrukas. Använd FIST när en kopia av ST0 avrundas till en skalär heltalsdestination och originalet ska ligga kvar. Behåll FIST och gemensam pop efter gränskontroll för heltalsarrayer. Förenkla aldrig över ett hoppmål. Bevara stackkontrakt, hjälprutinernas avrundningsläge och precision enligt §7. Ingen låt- eller nodspecifik kompilering.

### 62.3 – Import och verifiering
Använd `offset = round(shift);` vid ny DLL-import enligt §49. Ändra inga befintliga projekt. Verifiera halvtal, tecken, heltalsgränser, ogiltiga värden, konstanter, variabler och avrundningsläge efter andra operationer. Kör importtester och jämför ny lokal Fluxerator-import med §61 i stack-compact-relative-frequency. Kräv bitidentisk fullständig stereo mot §61 och mät maskinkod och data utan Crinkler. Publicera ingen låtdata.

## 63 – Genomgång av importerad DSP och genererad kod

Följ samtliga elva definitioner från aktiva 4klang-rutiner genom importörens DSP till §62:s relativa stack-compact-export. Skilj saknade DSP-primitiver från möjligheter i kompilatorn, skillnader i funktion och nödvändiga säkerhetskontroller. Pröva alternativa instruktioner för de största återstående kostnaderna i isolerade lokala kopior. Mät kod och data enligt §60, även för en kombination. Verifiera full stereo mot §62 innan en kombination rekommenderas. Redovisa antaganden, begränsningar och prioritering. Mätfas utan ändring av ordinarie export, låtdata i Git eller Crinkler.

## 64 – Generella kodval i stack-compact

### 64.1 – Flyttal
Använd direkta x87-minnesoperander för säker aritmetik, villkorliga flyttar för säker min/max och FST för omedelbar återläsning av ett redan representerbart Float32-värde. Bevara operandordning, mellanavrundningar, NaN-resultat och val av operand vid lika värden inklusive signerad noll.

### 64.2 – Villkor
Förenkla booleska uttryck och nolltester när representation och användning är kända. Bevara båda nollorna som falska och NaN som sant, utvärderingsordning och sidoeffekter.

### 64.3 – Index och register
Återanvänd register över säkra heltalsuttryck och jämförelser. Dela index och förenkla gränskontroller när loopens intervall och indexets livslängd bevisar säker åtkomst. Behåll övriga kontroller.

### 64.4 – Verifiering
Tillämpa reglerna enbart i §61:s kandidat, generellt med en rutin per definition. Behåll tidigare instruktioner vid osäkerhet. Bevara hoppmål, levande register, stackbalans och precision. Testa egna definitioner, randfall och avvisade förenklingar. Mät varje regel och kombinationen enligt §60 mot §62 och redovisa skillnader mot §63. Verifiera full bitidentisk stereo för Fluxerator och Beacon mot tidigare export i relativ frekvensordning. Ingen Crinkler eller publicering av låtdata.

## 65 – Datakostnad före packning

Stäm av hela skillnaden i initierade data mellan originalets 4klang och §64:s relativa frekvensordnade Fluxerator-export enligt §60. Dela upp patcharna per funktion, opkod och operandtyp. Redovisa skillnader i antal instanser och representation samt data i kodsektioner. Mät lokala alternativ för de största kostnaderna inklusive avkodning, separera brutto från netto och kontrollera full bitidentisk stereo mot §64 för rekommenderade prov. Dokumentera begränsningar och prioritering. Mätfas utan ändring av ordinarie export, Crinkler eller publicering av låtdata.

## 66 – Kortare patchoperander i stack-compact

### 66.1 – Exakta flyttalsoperander
Ersätt upprepade Float32-operander i multiplikation med signerad byte och exakt tvåpotensskala när samtliga instanser och beräkningen medger det. Stöd skalan 1/64 med befintlig normaliserad spegel. Pröva även indexbyte till delad tabell av exakta Float32-bitmönster vid återkommande värden. Bevara precision, tecken på noll, NaN och avrundningspunkter. Kräv besparing inklusive tabell och avkodning.

### 66.2 – Villkorliga adresser
Utelämna en avslutande adress som bara används vid ett visst flaggval eller när ingen av de testade flaggorna är satt. Bevisa åtkomst och korrekt framsteg i operandströmmen på samtliga vägar. Behåll adressen vid osäkerhet.

### 66.3 – Flaggor
Använd ledig hög bit i ett basindex för en flagga om alla index ryms. Slå ihop ett booleskt val med ett befintligt flaggfält när läsarna tillåter det. Maskera index och enskilda bitar så att övriga värden och villkor är oförändrade.

### 66.4 – Integration och verifiering
Genomför de sex reglerna generellt i §64:s stack-compact. Använd samma layoutbeslut för alla anrop till samma rutin oberoende av namn, opkodnummer och låt. Behåll en rutin per definition och avstå vid osäkra åtkomster, hopp eller referenser. Bevara tillämpliga opkodordningar, patchreferenser och dispatchvarianter. Uppdatera byteantal och normaliserade adresser. Behåll övriga exportvägar, DSP, import och låtar oförändrade. Testa egna exempel, flera instanser, gränsfall och avvisade regler. Mät kod och data enligt §60 mot §64 och §65. Jämför full stereo bitidentiskt mot §64 för Fluxerator och Beacon i relativ frekvensordning. Ingen LZ, Crinkler eller publicering av låtdata.

## 67 – Livslängd för DSP-värden

Jämför den aktiva maskinkoden för ENV, VCO och DLL i §66 och originalets 4klang enligt §60. Kartlägg x87-stack, temporärer, nödvändiga Float32-avrundningar, heltalsregister och gemensamma deluttryck. Skilj lagring över sample eller nodgräns från lokal återanvändning. Pröva alternativa instruktioner i lokala kopior och redovisa isolerade kostnader, kombination, säkerhetsvillkor och prioritering. Kontrollera full stereo bitidentiskt mot §66 för rekommenderade prov. Mätfas utan ändring av ordinarie export, LZ, Crinkler eller publicering av låtdata.

## 68 – Livslängdsoptimering i stack-compact

### 68.1 – Jämförelseflaggor och tillstånd
Återanvänd x87-jämförelsens flaggor efter min/max när nästa test mot samma gräns är ekvivalent, även vid lika värden, signerad noll och NaN. Förenkla steg i ett känt heltalstillstånd och ta bort initial lagring som bevisat skrivs över före läsning. Använd en vald modulationskälla direkt vid enda användningen när temporären är lokal och inga alias påverkas.

### 68.2 – Gemensamma uttryck och lagringar
Återanvänd booleska deluttryck och samma flyttalsjämförelse över grenar när register och flaggor tillåter det. Samla likadana Float32-lagringar efter ett grenval när alla vägar levererar ett värde på samma stackdjup och inget kan läsa destinationen däremellan. Behåll avrundningspunkten före vidare beräkningar.

### 68.3 – Loopar och index
Behåll läspositioner i heltalsregister, beräkna säkra heltalsadresser direkt och använd ett redan avrundat lokalt tappvärde på x87-stacken när det är säkert. Utnyttja kända tabellvärden, instansoperander och räknarintervall för att ta bort överflödiga kontroller av tabellindex och längd. Ta bort kontroll av skrivindex enbart vid bevis för hela intervallet inklusive startvärde, samtliga skrivare och omslag. Behåll kontroller av oberoende modulerade läspositioner.

### 68.4 – Precision och literaler
Utelämna en mellanavrundning vid tvåpotensskalning bara när resultatet bevisat bevaras, inklusive exponentgränser, tecken på noll och ogiltiga värden. Pröva heltalskonvertering följd av skalning, begränsade värden och skalning före addition. Behåll nödvändig Float32-avrundning före fract, bland annat vid 1 − 2⁻²⁵. Rensa literalposter när sista användningen försvinner utan att ändra återstående referenser.

### 68.5 – Integration och verifiering
Tillämpa reglerna generellt i §66:s Float32-kandidat efter operandval. Bevara en rutin per definition, alla instanser, opkodordningar och tillämpliga dispatchlayouter. Bevara stackkontrakt, beständigt tillstånd och sidoeffekter. Behåll tidigare kod vid otillräckliga bevis. Testa egna fall, gränsvärden och avvisade optimeringar. Mät kod och data enligt §60 mot §66 och §67. Verifiera full bitidentisk stereo för Fluxerator och Beacon mot §66 i relativ frekvensordning. Ändra inte övriga exportvägar, DSP, import eller låtar. Ingen LZ, Crinkler eller publicering av låtdata.

## 69 – Återstående kodskillnad efter §68

Jämför Fluxerators stack-compact-relative-frequency enligt §68 med originalets 4klang med USE_SECTIONS enligt §60. Redovisa instruktionsantal och byte för alla elva definitioner och övriga spelardelar utan dubbelräkning. Stäm av mot hela kodskillnaden och skilj funktionskostnader från tänkbara besparingar. Prioritera nästa mätning. Ingen ändring av export, DSP eller låtdata. Ingen packning eller publicering av låtdata.

## 70 – Synkad oscillator och deklarativa reglage

### 70.1 – Stämning och migrering
Använd §5:s gemensamma Semitones och Cents för Note och Sync. Sync utgår från en period per fjärdedel oberoende av not och Ratio. Hz förblir oberoende av stämningen. Vid 120 BPM ska −12, 0 och +12 ge 1, 2 och 4 Hz. Behåll lägesindex, startfas, trigger, modulation och Global. Ta bort Division från nya Osc. Vid inläsning av fabriks-Osc med 14 rader tas rad 10 (nollbaserat index) bort och senare kabelindex minskas. I Sync översätts gammalt heltalsindex 0…5 till (index − 2) × 12 halvtoner med noll cents. Bevara stämning i Note och Hz. Avvisa felaktigt index. Äldre uttrycklig DSP behåller sin egen kod och funktion även i Global. Kontrollera VM, stack, export och äldre patchar.

### 70.2 – Deklarativ presentation
Behåll §7:s heltal, listor och nparam. Tillåt också kontinuerliga Float32-reglage med explicit intervall, exempelvis `param attack "Attack" [float 0.001, 2] [display 1000, 0, " ms"] = 0.01;`. Använd ändliga stigande gränser och standardvärde inom intervallet, utan normalisering eller kvantisering. Begränsa skrivningar till intervallet och använd nedre gränsen vid NaN. Ändpunkterna ska vara nåbara även vid stora eller tätt liggande flyttal. `[log]` efter intervallet ger logaritmisk reglageposition för strikt positiva floatintervall. Valfri `[display faktor, decimaler, "suffix"]` efter intervall och eventuell log skalar enbart visningen i editorns enheter, med positiv ändlig faktor och 0…6 decimaler. Gäller även heltal och nparam, inte listor. Avvisa ogiltiga deklarationer. Utan format behåll nuvarande visning för befintliga typer. Beskriv syntaxen i DSP-hjälpen.

Använd samma reglage från deklarationer i fabriksnoder och egna noder. Deklarera OSC:s Hz och Level samt ADSR:s fyra intervall i DSP med bibehållna standardvärden. Visa Hz med enhet, ADSR-tider som hela ms och sustain i procent med en decimal. Undvik enhets- och namnspecifik presentation och ge samma radgeometri för lika innehåll. Behåll äldre otypade reglage vid inläsning.

### 70.3 – Listval i noddialogen
En parameter med citerade alternativ ger heltalsindex från noll i deklarationsordning. Visa korta listor som direkt klickbara alternativ med markerat aktuellt val när alla etiketter ryms i noddialogens reglage. Använd §72 för två alternativ och längre listor. Behåll förbudet mot Note i Global Osc. Verifiera med egna noder och fabriksnoder.

### 70.4 – Osignerade byte
Använd §7:s minsta format för deklarerade intervall och listor. I x87-nodrutiner väljs operandbredd efter faktiska värden i en delad heltalskolumn. Om alla ryms i 0…255 och något överstiger 127, använd en byte med nollutvidgning i både heltalsväg och x87-väg. Behåll signerad läsning för −128…127 och bredare representation vid behov. Verifiera särskilt 127, 128 och 255 samt negativa och större värden.

## 71 – Förstudie av datatyper, parametrar och deklarativa gränssnitt

Jämför möjliga deklarationer för absoluta och normaliserade parametrar, enum, skalning, visning och beroenden. Pröva dem mot oscillator, ADSR, panorering, filter, delay, gain och egna noder. Skilj lagring, tillåtet intervall, DSP-värde, presentation och export. Redovisa precision, ändlägen, kompatibilitet, konsekvenser för projektformat, editor, VM, JIT och x87 samt reproducerbara kostnader för alternativa normaliseringsstrategier. Ange rekommendation och öppna beslut. Endast förstudie. Ingen ny syntax, migrering eller ändring av körbar produkt.

## 72 – Automatiska reglage i noddialogen

### 72.1 – Val och layout
Visa numeriska parametrar som rattar med befintliga intervall, steg, enheter och linjär eller logaritmisk skala. Visa ett tvåval som en omkopplare med aktuellt namn. Visa övriga listor som direktval med markerat alternativ när alla knappar med sina texter ryms på en rad i den tilldelade cellen. Annars används en stegad ratt med aktuellt alternativ. Ett enda möjligt värde är stilla. Använd samma regler för fabriksnoder, egna noder och äldre listval. Behåll Global Osc-begränsningen från §70 och specialväljaren för projektvariabler enligt §34.

Ge varje parameter en egen cell i deklarationsordning. Etiketter och listor får inte flytta grannarna. Korta långa texter inom cellen. Alla 16 parametrar ska vara åtkomliga i minsta fönster enligt §27. Rattarna har gemensam grundstorlek, tydlig pekare och utslag i nodens accentfärg. För intervall på båda sidor om noll markeras noll och utslaget utgår därifrån.

### 72.2 – Interaktion
Dra vertikalt uppåt för att öka och nedåt för att minska. Ett tryck utan rörelse på en ratt ska behålla värdet. Shift under drag ger finare steg utan hopp. Alla val ska vara åtkomliga även för listor med 256 alternativ. Klick på en omkopplare växlar värdet. Dubbelklick på ett reglage återställer dess giltiga standardvärde. Byte mellan olika knappar i en grupp är direktval. Ett otillåtet standardvärde för Global Osc får inte aktivera Note. Bevara liveuppdatering, fokus, felhantering och instansvärden enligt §27. Avbryt drag vid fokusförlust.

### 72.3 – Avgränsning
Det här gäller noddialogen med befintlig DSP-syntax. Valet av reglage ska kunna återanvändas med framtida namngivna enum och typade parametrar. Egna grafiska ui-block, nya deklarationer, kontextberoende standardvärden, ny normalisering och ändrad export ingår inte. Verifiera interaktion och ritning för egna noder och fabriksnoder.

## 73 – Typade parametrar och kontextberoende presentation

### 73.1 – Deklarationer i nodens DSP
Tillåt lokala `enum Mode { MS, SYNC };` med 1…256 unika identifierare i ordning från noll. `param Mode mode default Mode.MS;` ger ett u8-listval enligt §72. Kvalificerade namn som Mode.SYNC är heltalskonstanter i DSP-uttryck. Avvisa okända typer, medlemmar, fel enum i default och dubbla typer. `param i8 transpose range -48, 48;` ger absolut heltal. Stöd i8, u8, i16, u16 med hela typintervallet som förval och int i DSP. `param f32 rate range 0.1, 10 default 1;` ger float (förvalt 0…1), med valfri log för positiva intervall. Inga nya beräkningstyper, fixed point eller bredare heltal.

`nparam cents range -99, 99;` och `uparam level label "Level" default 100;` använder heltalssteg inom −100…100 respektive 0…100, dessa gränser gäller utan range. DSP får float från råvärdet delat med 100, även vid smalare intervall. Skrivning i DSP-enheter begränsas och avrundas till närmaste steg, halva steg från noll. Behåll §7 och §70 för befintliga deklarationer med citerad etikett och hakparenteser i fabriksnoder samt otypad param. Ingen låtmigrering.

Valfria fält i valfri ordning, högst en gång per nivå. label har identifieraren som förval och default anges i råenheter, förvalt noll (första enumvärdet). Kräv explicit giltigt default om noll inte ryms. Avvisa tomma etiketter, ogiltiga intervall, bråktal för heltalsfält och värden utanför typen. Enum har namngivet default och saknar range, log och format.

### 73.2 – Format
För numeriska parametrar anger `format "{raw} ms"` eller `format "{val:.2} s"` en textmall med ett eller flera fält. raw visar råvärdet, val det kvantiserade DSP-värdet. Valfri precision 0…6 decimaler. Tillåt enkel skalning i fältet som `{val * 1000:.1}` och `{raw / 2}` med ändlig talkonstant, ingen division med noll. Avvisa ogiltiga mallar vid kompilering. Visa råvärde utan mall. Format ändrar aldrig ljud.

### 73.3 – Lägen
```
enum Mode { MS, SYNC };
param Mode mode;
uparam duration label "Time" default 50 format "{raw} ms" {
    when mode == Mode.SYNC { label "Division" range 1, 16 default 4 format "1/{raw}" }
};
```
Tillåt ett block på numeriska parametrar efter basfälten. Villkoren jämför samma tidigare deklarerade enumparameter med olika värden av rätt typ. Avvisa dubbletter och okända referenser. Varje gren ärver basens fält och kan ersätta label, range, default, format och ange visible true eller false (förvalt true). Intervall ska rymmas inom basens. Aktivt default ska vara giltigt. Utan träff gäller basen. Använd aktivt default vid ny instans och dubbelklick. Vid lägesbyte behåll giltiga värden, återställ övriga till aktivt default. Dolda reglage går inte att redigera och behåller sin DSP-plats. Uppdatera per instans vid redigering och laddning. Samma färdiga värden till ljud och export, ingen presentation på ljudtråden.

### 73.4 – Verifiering
Prova giltiga och felaktiga deklarationer, gränser, standardvärden, text, lägesbyte och olika instanser. Jämför typade värden i VM och stackspelare med explicit DSP. Använd §72 även för nya val. Beskriv syntaxen med körbara exempel i DSP-hjälpen. Egna ui-block och nya exportkodningar ingår inte.

## 74 – Typade fabriksnoder

### 74.1 – Enumetiketter och deklarationsordning
Utöka §73 med valfri etikett per medlem, exempelvis `enum Wave { Sine, Hold label "S&H" };`. Använd identifieraren i koden och den icke-tomma etiketten i listan. Utan label visas identifieraren. Tillåt att väljaren i when deklareras senare i samma nod. Enumtypen ska vara känd vid villkoret. Kontrollera efter deklarationerna att väljaren är en enumparameter av rätt typ och använd dess faktiska standardvärde för initialisering, även när den deklareras sist. Avvisa okända väljare, fel typer, blandade väljare och dubbla grenar. Ett block med en enda gren får även använda `!=` för att matcha alla utom ett värde.

### 74.2 – Oscillator och ADSR
Ersätt fabriks-Osc:s deklarationer enligt §73. Behåll 13 rader, portindex, vågformer inklusive S&H, lägen och stämning enligt §70. Använd namngivna enumvärden i DSP. Ratio är f32 i 0…1 med standard 0,0625 och visad multiplikator gånger 16. Level och Hz behåller kontinuerliga intervall och Hz logaritmisk skala. Semitones och Cents är i8 med befintliga intervall. Offset, Pulse Width och Start Phase är uparam i hundradelar, förval 0, 50 respektive 0. Visa Ratio bara i Note, Frequency bara i Hz, Semitones och Cents i Note och Sync, Pulse Width bara för Pulse. Använd generiska when-villkor. Låt kablar, plats och instansvärden bestå vid byte. Gäller även ny LFO, Global och återöppning. Behåll ADSR:s fyra kontinuerliga f32-intervall, standardvärden, enheter och kurvor enligt §70 med format enligt §73.

### 74.3 – Övriga DSP-mallar
Konvertera alla aktiva fabriksfiler i src/designer/model med parameterdeklarationer till §73. Undanta historiska osc_division.dsp. Behåll råa heltal med minsta lämpliga explicita heltalstyp, etiketter, ordning, gränser och startvärden. Använd namngivna enum för listor och jämförelser. För Resonance används kontinuerliga f32 med intervall 0…1 för att behålla exakta standardvärden. För Delay gäller §77. Behåll befintliga säkerhetsgränser i DSP. Inga nya migreringar av äldre låtar.

### 74.4 – Verifiering
Prova fabriksmallarna med parsern och i designern. Verifiera synlighet från start, vid byte och efter sparning, värden, standardstämning, enumetiketter, ADSR-visning och oförändrade kabelindex. Kör ordinarie tester för DSP, VM, stack och export. Uppdatera DSP-hjälpen och bilden av noddialogen.

## 75 – Export av hundradelar och mätning med Crinkler

### 75.1 – Exakta byteoperander
Pröva en separat storlekskandidat `dsp-percent` från den ordinarie Float32-exportens delade nodrutiner efter vikning. Ersätt en återkommande fyrabytes Float32-kolumn med en signerad byte per instans endast om varje bitmönster exakt återbildas av ett heltal i −100…100 delat med 100 och avrundat till Float32. Utgå från faktiska värden oavsett nodnamn och deklaration. Bevara −0, avvikande närliggande värden, icke-ändliga värden och överlappande heltalsläsningar utan omkodning. Behandla flera oberoende fält i samma rutin och alla anrop inklusive opkodalias. Behåll en rutin per definition, ordning, Global-gränser, befintlig /128-kodning, tillstånd, register, stackdjup och avrundningspunkter.

### 75.2 – Gemensam avkodning och urval
Bygg högst en gemensam Float32-tabell i BSS vid renderstart med exakt division med 100 före lagring. Ingen ny division per sample. Skapa bara en kandidat när de sparade operandbyten täcker en konservativ uppskattning av initiering och extra kod vid läsning. Avstå vid osäker layout och behåll alltid ursprunglig export. Använd befintligt urval för F6, CLI-packning och `--export-variants … --dsp`. Snabbexport och Extended ska vara oförändrade. Packad storlek och befintlig ljudverifiering avgör om kandidaten får väljas.

### 75.3 – Verifiering
Testa alla 201 råvärden, blandade skalor, signerad nolla, avvikande bitmönster, flera fält, liten patch utan vinst och layoutgränser. Jämför hela stereoströmmen bitvis mellan referens och kandidat i Win32. Mät minst två reproducerbara fall med olika antal instanser eller värdefördelning, utan lokala låtfiler. Redovisa patchbyte, kod, initierade data, extra BSS och faktisk EXE-storlek med samma NASM, värd och Crinkler-inställningar. Dokumentera både vinster och eventuella förluster. Ordinarie tester ska fungera utan externa packverktyg.

## 76 – Flyttbara nodfönster i patchredigeraren

### 76.1 – Öppning, ordning och placering
Tillåt flera samtidiga nodfönster i Instrument och FX utan mörkläggning. Dubbelklick enligt §27 öppnar ett kompakt fönster per nodinstans. Nytt dubbelklick på noden tar fram befintligt fönster och återställer det om det är minimerat. Klick på ett fönster lyfter det överst och markerar noden i grafen. Placera nya fönster förskjutet och utnyttja ledigt utrymme. Dra i rubriken för att flytta och dubbelklicka där för att minimera till rubriken eller återställa. Behåll separat namnfält enligt §29. Fönster och samtliga 16 reglage ska rymmas även vid minsta storlek, efter drag och vid ändring av programfönstrets storlek. Håll verktygsraden och klaviaturen fria.

### 76.2 – Inmatning
Endast översta träffade fönstret får musklick. Blockera genomklick, högerklick och zoom under fönstren. Behåll musgrepp vid drag utanför fönstret och avbryt drag vid fokusförlust. Klick utanför lämnar fönstren öppna och går direkt till graf, bibliotek eller flikar. Tillåt fortsatt kabeldragning, provspelning och transport med F5. Behåll reglage enligt §72 och §74, namnredigering, typstatistik, Make Unique, variabelväljare och Edit DSP. Fönster får inte ta inmatning från kodeditor, sökning eller modala vyer. Esc avbryter först eventuell namnredigering, annars stängs översta fönstret. Shift+Esc stänger alla i den aktuella patchen. Stängknappen gäller bara sitt fönster. Fönsteråtgärder får inte starta om ljudet eller ändra patchdata.

### 76.3 – Livslängd och verifiering
Kom ihåg öppna fönster, ordning, position och minimering per patch under sessionen. Dölj vid byte till annan vy och återställ vid återkomst. Håll instrument och FX åtskilda. Vid borttagning ska övriga fönster följa rätt nod och patch även när index ändras. Nya och ersatta patchar samt nyöppnade låtar ärver inga gamla fönster. Spara inte fönster i projekt eller export. Uppdatera delade namn och instansantal även i andra öppna fönster. Verifiera med överlappande fönster, minimering, flytt, storleksbyte, tangentbord, redigering, patchbyte och borttagning. Uppdatera hjälpen och visa arbetsflödet med en bild. Pin över flera vyer ingår inte.

### 76.4 – Publicerad nodgrupp
Tillåt en valfri `group "Generator";` i nodens deklarationer, i valfri ordning med `label`. Gruppen gäller hela nodtypen. Trimma text och avvisa tom eller upprepad deklaration. Behåll identifieraren group i äldre giltiga uttryck. Grupp och etikett är presentationsdata som inte ändrar DSP-identitet, exekvering eller export. Bevara grupp i DSP-källan vid namnbyte och sparning. Visa deklarerade grupper från projekt och nodfiler i bibliotekets grupplista, sökning och filtrering. Uppdatera listan när gruppen ändras. Behåll fabrikskategorierna och filtren Project och User. Grupper ska kunna nås även när de inte ryms samtidigt i panelen. Utan group gäller befintlig kategorisering. Verifiera parser, filtrering, omgruppering och sparning.

## 77 – Gemensam modulerad stereodelay

### 77.1 – Fabriksbibliotek
Ersätt Delay / Reverb, Chorus och Flanger med en enda redigerbar Delay i FX (`delay.dsp`, Unit::Delay). Ta bort Phaser utan ersättning. Behåll Comb Filter. Sökning på delay, echo, reverb, chorus och flanger hittar Delay. Inga äldre mallar eller låtmigreringar. Uppdatera hjälp med inställningar för varje effekt. Ingen specialkod i editor, ljudmotor eller export.

### 77.2 – Linjer och modulation
Utgå från Fluxerators GO4K_DLL med oberoende stereo och vanliga Synthen-reglage, utan effektväljare. Använd `in l`, `in r`, `out left`, `out right`. Time (`time`, u16 1…1000 ms, 250) och Count (`count`, u8 1…8, 1) styr längd och antal parallella linjer per kanal. En linje ger Time i ms. Flera ger de första Count av 1116, 1188, 1276, 1356, 1422, 1492, 1556, 1618 sample till vänster och 24 längre till höger vid 44 100 Hz och Time 250. Skala proportionellt med SR och Time. Avrunda längder halva uppåt till minst ett sample. Dela 96 000 ljudceller mellan två kanaler med fast kanalgräns. Begränsa längden till 48 000 vid en linje, annars 6000 per linje. Separat dämpningsminne och ringindex per linje. Hantera ändrade längder och antal säkert.

Kontinuerliga f32-reglage Pre Gain (`pregain`, 0.5), Dry (`dry`, 1), Feedback (`feedback`, 0.625), Damp (`damp`, 0.375), Rate (`rate`, 0), Depth (`depth`, 0) har området 0…1 utom bipolär Feedback −1…1. Ge alla sex additiva modulationsportar med suffix mod och begränsa summan till reglagets område. Begränsa Feedback till ±0.984375 och Damp till 0.984375. Stega gemensam heltalsfas enligt §6 från noll med Rate⁴/1024 varv per sample före sinus. Verifiera fortsatt svep vid sänkning från Rate 1 till 0.0625. Läs framåt från skrivindex med heltalsoffset roundEven((1 + sinus) × Depth⁴ × 1024), begränsat till längd minus ett före wrap. Ingen interpolation. Summera lästa tappar per kanal utan normalisering. Filtrera varje tapp med tapp + Damp × (minne − tapp), spara som minne och skriv insignal × Pre Gain² + Feedback × minne. Addera insignal × Dry till summan och DC-filtrera resultatet per kanal med y = x − föregående x + 0.99609375 × föregående y.

### 77.3 – Verifiering
Verifiera bibliotek och sökning, reglage, impulssvar för enkel och åttafaldig delay, kanalgränser, positiv och negativ återkoppling, dämpning, modulation, DC-filter och extrema inställningar. Jämför VM och fast stackspelare, testa livebyten och uppdatera Win32-provet. Behåll täckning för övriga effekter. Ordinarie tester ska fungera utan lokala originalfiler.

## 78 – Delay med Ms, Sync och Note samt förberäknade längder

### 78.1 – Tid och tonhöjd
Behåll §77 med följande ändringar. Ersätt Dry Mod med Mode inom 16 rader, behåll Dry och övriga fem modulationsportar. Använd vanlig DSP och `enum Mode { Ms, Sync, Note };`. Lägg Mode före Time bland reglagen. Använd samma u16-reglage time med when och reglerna i §73. Ms är startläge med oförändrade tider. Sync visar Division 1/n för n = 1…64 med standard 8. En helnot är fyra slag. En linje ska ge närmaste antal sample (halva uppåt) till SR × 240 / (BPM × n) utan avrundning till ms. Exempel vid 120 BPM och 48 kHz ger 1/8 12000 sample. Note visar Key 1…120 med standard 58 (A4). Använd spelad ton via nin för 1…120, annars 58. Addera Key − 58 halvtoner och använd en period av 440 × 2^((ton + Key − 116)/12) Hz. Utan spelad ton, inklusive i FX och Global, styr Key tonhöjden. Behåll Global-stöd för fabriksmallen. Vid flera linjer ersätter den valda tiden 250 ms som skalbar rumstid enligt §77 (250 ms ger referenslängder vid 44100 Hz). Alla lägen begränsar längden till 1…48000 respektive 1…6000 sample. Begränsa även råa time-värden i DSP. Behåll samma signalväg, buffert och reglage i övrigt. Inga låtmigreringar.

### 78.2 – Gemensam u16-tabell vid låtexport
Förberäkna fasta delaylängder i Ms och Sync vid export, inklusive flera linjer. Lagra som osignerade 16-bitarsord i gemensamma läsdata enligt §49 med basindex per instans. Återanvänd identiska längdföljder. Inga kopior i normaliseringsspegel eller skrivbart projektminne. Dynamisk Note ska beräknas under uppspelning. Behåll en enda rutin per definition även vid blandade lägen enligt §52. Gör optimeringen generell för statiskt beräkningsbara heltalsvärden i korta fasta loopar. Ingen igenkänning av nodnamn, fil, reglagenamn eller källtext. Endast säkert bevisade värden i 0…65535 får ersättas. Bevara ordning, sidoeffekter och tillstånd. Fall tillbaka på ordinarie kod när bevis eller utrymme saknas. Överskriv inte användarens projekttabeller.

### 78.3 – Verifiering
Prova lägesbyten, format, notperiod, BPM, flera samplingsfrekvenser, Global, stereo och gränser. Testa även en fristående DSP-definition, blandade och upprepade instanser, tabellord över 32767, dynamiska värden och negativa resultat. Kontrollera genererad NASM och jämför Win32 med stackspelaren. Uppdatera DSP-hjälpen. Ingen packad storleksvinst förutsätts.

## 79 – Presets i nodens DSP-kod

### 79.1 – Deklaration och värden
Tillåt namngivna block bland nodens deklarationer, exempelvis `preset "Chorus" { mode = Mode.Ms; time = 20; rate = 0.32; }`. Valfritt semikolon efter blocket. Behåll preset som giltigt identifierarnamn i andra sammanhang. Trimma namn och avvisa tomma eller dubbla namn oavsett skiftläge. Behåll deklarationsordningen. Ett tomt block återställer alla deklarerade standardvärden. Presets är nodmetadata och får inte deklareras i projektkoden.

Tillåt en tilldelning per parameter med numerisk konstant i samma enhet som default eller kvalificerat enumvärde av rätt typ. För nparam och uparam enligt §73 anges hundradelar som råa heltal. Tillåt även äldre numeriska reglage enligt deras deklarerade skala. Avvisa okända namn, signalportar, lokala variabler, fel enum, icke-ändliga värden, uttryck, bråktal för heltalsreglage och värden utanför aktivt intervall vid kompilering. Lös alla enumval först oberoende av tilldelningsordning. Varje utelämnad parameter, även dold, ska få deklarerat standardvärde för det valda läget enligt §73. Tidigare reglagevärden får inte påverka resultatet.

### 79.2 – Nodfönster och ljud
Visa en presetväljare endast för noder med presets. Visa matchande namn utifrån aktuella värden (första träff) eller Custom och gör alla presets åtkomliga även i minsta fönstret med 16 rader. Behåll §76 och ordinarie reglage. Ett val gäller enbart aktuell instans. Uppdatera synlighet, etiketter, intervall och värden samtidigt. Validera hela valet inklusive Global innan något ändras. Vid fel behåll tidigare värden och visa felet. Skicka ändringar samlat med befintlig ControlBatch till berörda ljudköer utan omstart, grafbyte eller förlorade kablar. Tillåt fortsatt manuell redigering. Spara vanliga slutvärden och källkod. Inget beständigt presetindex. Ändringar av presetdefinitioner ska inte appliceras automatiskt.

### 79.3 – Bibliotek och export
Lägg till Echo, Chorus, Flanger och Reverb i Delay enligt startvärdena i DSP-hjälpen. Inkludera deklarerade presetnamn i bibliotekets sökning för fabrik, projekt och nodfiler, utan hårdkodade presetnamn i sökorden. Behåll §76.4. Bevara block vid namnbyte, sparning och återläsning. Presets ska sakna inverkan på DSP-identitet, exekvering, antal kodvarianter och exporterade byte vid lika slutvärden. Verifiera med parserfel, enum och when, normalisering, flera instanser, fönster, ljuduppdatering, sökning, återläsning och jämförelse av genererad NASM. Uppdatera DSP-hjälpen med körbart exempel.

## 80 – Gemensam Stereo In

Visa endast Stereo In och Mono In som fabriksingångar för spår i FX-biblioteket. Stereo In ersätter Audio Input även i Ny FX (§40). Låt sökordet audioin hitta Stereo In. Behåll DSP-deklarationen audioin och separata utgångar left och right.

Den första Stereo In använder standarddestinationen Stereo In med ID 0, även om det redan finns monoingångar. Varje ytterligare Stereo In och varje Mono In får ett eget namn och ID enligt §38.2. Tillämpa samma regel vid infogning från fabrik, projekt och nodfil. Om standardnoden tas bort finns destination 0 kvar. Behåll alla andra namn, ID:n och spårbindningar. Nästa Stereo In återställer standardnoden. Avvisa dubbla standardnoder vid laddning.

Verifiera bibliotek, ny FX, kopior, borttagning och återställning, sparning och återläsning samt asymmetrisk stereo enligt §38.3.

## 81 – Inbyggda VM-instruktioner och dynamiska nodanrop

### 81.1 – Patchprogram
Sänk grafen till en explicit följd av dynamiska DSP-anrop och inbyggda VM-instruktioner före x87-generering. Använd samma dispatch, exportlokala frekvensordning, slutmarkörer och stöd för separata kommando- och operandströmmar enligt §35 och §54. Ta endast med använda rutiner. Tillåt storleksoptimering av dynamiska rutiner enligt §52. Behåll befintliga exportalternativ som jämförelse och säker reservväg.

### 81.2 – Stack och minne
Tillhandahåll MULP, ADDP, SUBP, DUP, POP, SWAP, ZERO, ONE, FLD och FSTO. FSTO skriver och poppar. FADD adderar till en slot och poppar. MSTO och MADD multiplicerar först signalen med en faktor. Utelämna neutral multiplikation. Använd första skrivning och följande additioner där läsordning, precision, livslängd och återkoppling tillåter det. Voice och Global ska gå att särskilja. Tillåt att förberäknad layout kodar område och slot i en byte utan extra områdesoperand. Behåll §35:s stackbudget och §37:s precision. Matcha faktiska operationer oberoende av nodnamn. Lämna osäkra fall i dynamisk kod.

### 81.3 – Verifiering
Verifiera dynamiska källor följda av stackmultiplikation, flera bidrag till en destination, separata områden, operandordning, utelämnade rutiner och kommandoström med delade rutiner. Jämför ljud i referens och Win32. Mät kod, data och packad storlek mot tidigare väg där underlag finns. Pröva delad ingång via CF för STORE och ADD där det är säkert. Låt faktisk storlek och ljudverifiering avgöra packningsval.

## 82 – DEC-dispatch utan hopptabell

### 82.1 – Namn och ordning
Använd CODE_ för skriptade noder och VMOP_ för fasta instruktioner inklusive ACTIVE och END i den tabellfria ASM-koden. Dela en exportlokal ID-rymd. Reservera ID 0 för VMOP_END. Tilldela övriga ID:n från 1 i fallande frekvens enligt §19 och §54 per lagrad ström. Använd stabil ordning vid lika frekvens. Bevara breda opkoder och samtliga operandbyte.

### 82.2 – Dispatch och val
Låt --export-vm använda DEC EAX utan node_table. Pröva en kedja med rutiner direkt efter JNZ, en tät kedja med JZ till separata rutiner och en blandning med små VM-rutiner i kedjan. Låt END falla igenom till RET. Pröva även CALL till DEC-kedjan per instruktion så att varje nod avslutas med RET. END ska då ta bort den extra returadressen. Använd denna anropsform i --export-vm. Bevara delade CF-ingångar och stackkontrakt. Prova sammanflätad och där möjligt separat ström. Inkludera alternativen i --export-variants och packarens verifierade storleksval. Behåll §81 för diagnostiska jämförelser.

### 82.3 – Verifiering
Kontrollera namn, gemensamma ID:n, frekvens, END, Global, Voice, ACTIVE, delade ingångar och breda ID:n. Assemblera, jämför Win32-ljud bitidentiskt och mät kod, data, Crinkler-storlek och renderingstid mot §81 med samma underlag.

### 82.4 – Tabellfri standardexport
F6 Snabb ASM, --export-asm, --export-demo och --export-vm ska använda samma tabellfria Float32-spelare med CALL, DEC EAX, JNZ och RET. Även Minsta ASM och Minsta EXE ska enbart kunna välja tabellfria CALL/RET-spelare. Avbryt vid fel utan att falla tillbaka på node_table. Endast interna referenser och den diagnostiska jämförelsen --export-variants får innehålla äldre tabeller. Kontrollera F6 och CLI på samma låt och kontrollera den packade vinnaren.

## 83 – Strukturerad kodgenerering och skyddad VM-kod

### 83.1 – Representationer och pass
Använd tre strukturerade representationer med typade noder och besökare, ScriptNode/ScriptVisitor, AsmNode/AsmVisitor och JitNode/JitVisitor. Återanvänd befintlig typad DSP-IR och Cranelifts IR där de passar. Besökare för analys läser strukturen. Transformerande pass gör uttryckliga ändringar. En pipeline styr passens ordning och behörigheter. Varje pass ska gå att testa separat.

BasicScriptVisitor kör ConstantFoldingScriptVisitor och DeadCodeVisitor före förgreningen till editor och export. Bevara precision, villkor, slumpsekvens, beständigt tillstånd och andra sidoeffekter. Editorn går vidare via ScriptToJitVisitor och CompileJitVisitor till maskinkod. Exporten får köra ytterligare skriptpass före ScriptToAsmVisitor. Behåll gemensam specialisering per noddefinition enligt §52.

### 83.2 – Gemensam ASM och en enda skrivare
ScriptToAsmVisitor bygger CODE_-rutiner. Patchgrafen bidrar med instruktionsström och operander. VM och sequencer bygger sina rutiner direkt i samma ASM-struktur. Representera sektioner, symboler, referenser, instruktioner, operander, råbyte och data explicit. Ingen separat VM-AST krävs. Välj använda VMOP_, tilldela ID:n och bygg dispatch enligt §81–82 innan layouten skyddas.

Kör ASM-passen på strukturen. AsmWriterVisitor skriver NASM-text först efter sista passet. Inget optimeringspass får läsa tillbaka genererad ASM-text för att hitta eller ändra kod. Det gäller även varianter för storlekssökning och packning.

### 83.3 – Skydd per ASM-block
Tillämpa skyddet centralt i passkedjan, även för ändringar som korsar blockgränser.

| Policy | Användning | Tillåtna ändringar |
|---|---|---|
| Frozen | VMOP_, dispatch, sequencer och spelarens fasta rutiner | Inga optimeringsändringar |
| SizeOnly | Patchdata | Endast verifierad storleksminskning med bevarade referenser och beteende |
| Full | CODE_ | Tillåtna pass med bevarade kontrakt och ljudkrav |

Skydda hela sammanhängande Frozen-regioner med alla ingångar och delade svansar. Bevara instruktioner, råbyte, ordning, relativa ingångsoffset och fysisk layout. Tillåt varken inlining, kodextraktion, omplacering, extra hopp, instrumentering, utfyllnad eller automatisk justering av alignment. Skydda även register, flaggor, stackkontrakt och fallthrough. Andra block får inte orsaka att en skyddad instruktion växer. Kontrollera efter assemblering att endast förutbestämda referensfält har lösts inom sina givna bredder. Förkasta en kandidat som bryter skyddet även om hela filen packas mindre.

### 83.4 – Verifiering
Använd följande handskrivna exempel som test av två ingångar i en Frozen-region.

```asm
VMOP_MADD_node:
    stc
    db 0xB0
VMOP_MSTO_node:
    clc
    movzx eax, byte [ecx]
```

Kontrollera i assemblerad kod att prefixet är exakt F9 B0 F8 och att MSTO börjar två byte efter MADD. MADD avkodar B0 F8 som mov al, 0xF8 och behåller CF=1. MSTO kör clc och ger CF=0. Den gemensamma laddningen ersätter EAX och bevarar CF. Verifiera båda vägarna genom villkorlig addition och lagring. Exemplet föreskriver inga nya opkoder.

Pröva otillåtna ändringar från både lokala och blocköverskridande pass. Kontrollera att skyddet stoppar dem, att SizeOnly avvisar lika stora och större resultat och att Full fortfarande kan optimera skriptkod. Jämför editor och export mot respektive referens enligt befintliga precisionskrav. Verifiera §82.4 och redovisa kodbyte, databyte och packad storlek separat före och efter migreringen.

## 84 – Lokala DSP-värden på x87-stacken

### 84.1 – Livslängd och kodgenerering
Analysera skriptade noders lokala Float32-värden före fysisk slotplacering i tabellfri export. Behåll ett värde på x87-stacken när dess enda skrivning och samtliga läsningar bildar en säker kort sekvens. Stöd direkt läsning, två direkta läsningar och en läsning efter en oberoende enkel laddning. Bevara operandordning även vid subtraktion och division. Eliminera oanvända minnesplatser. Kräv samma säkra plan vid alla anrop av en definition enligt §52.

Behåll minnesvägen vid osäker livslängd, andra läsare, tidigare sample, återkoppling, delade signaler, heltal, faslagring, möjlig alternativ ingång eller otillräcklig stack. Bevara alla Float32-avrundningar som påverkar resultatet. Kontrollera stackdjup med befintliga signaler, hjälprutiner och åtta register. Inga ändringar av fasta VM-instruktioner eller deras kontrakt enligt §83. Utgå från generella operationer oberoende av låt, nodnamn och instrument.

### 84.2 – Verifiering
Testa positiva och blockerade fall, delade definitioner, hopp, ordning, precision och stackdjup. Jämför faktisk Win32-rendering bit för bit med referensen. För Fluxerator-shared vid 44,1 kHz jämför Snabb ASM före och efter med oförändrade verktyg och uppspelningskod. Redovisa kod, data, BSS och Crinkler-storlek. Skilj minskad minnestrafik från uppmätt bytevinst.

## 85 – Strict och Compact vid export

### 85.1 – Val av precision
F6 ska erbjuda Strict och Compact för Snabb ASM, Minsta ASM och Minsta EXE. Strict är förvalt och bevarar tidigare Float32-beteende enligt §37.8. Compact använder befintlig Extended-kodgenerering för skriptad DSP med x87-mellanvärden och bibehållna minnesskrivningar. Ljudet kan avvika från Strict. Visa detta i dialogen. Behåll valet vid formatbyte. Ändra inte editorns ljudmotor, låtformat eller fasta VM-kod. CLI väljer Compact med --compact efter utdata för --export-asm, --pack-asm och --pack-exe. Utan flaggan gäller Strict. Diagnostikflaggor behåller sina betydelser.

### 85.2 – Verifiering inom valt läge
Snabb ASM i valt läge är PCM-referens för packning i samma läge. Compact får avvika från Strict men måste fortfarande kräva bitidentiskt ljud i båda kanalerna för hela låten mot sin egen referens. Inga toleranser eller tyst byte av referens. Behåll säker publicering och avbrott. Testa förval, aktivering, formatbyte, CLI, en hörbar eller numeriskt mätbar skillnad och packad återbyggbar vinnare mot respektive referens. Mät Fluxerator-shared vid 44,1 kHz.

## 86 – Kortlivade lokaler i Compact

### 86.1 – Precision och livslängd
Även Compact ska behålla privata mellanvärden på x87-stacken för de tre säkra läsmönstren i §84.1. En eliminerad temporär skrivning behöver i Compact inte avrunda mellanvärdet till Float32. Detta ersätter §85.1 endast för dessa privata temporärer. Behåll alla skydd i §84.1 för andra läsare, beständigt tillstånd, kontrollflöde, typ, operandordning, stackbudget och gemensam plan per definition. Strict ska ha kvar samma avrundningar. Ändra inte fasta VM-rutiner, editor eller filformat.

### 86.2 – Verifiering
Testa delad kod och borttagna minnesplatser i Compact samt Win32-rendering med en beräkning där mellanprecisionen påverkar resultatet. Kontrollera bevarat tillstånd mellan sample. Kräv bitidentiskt ljud mot det valda lägets aktuella snabbexport vid packning enligt §85.2. Jämför Snabb ASM för Fluxerator-shared vid 44,1 kHz före och efter, inklusive Strict, Compact, hela Compact-renderingen, sektionsstorlekar och Crinkler.

## 87 – Spara Float32 utan att lämna x87-stacken

### 87.1 – Direkt återläsning i Compact
I skriptad DSP för tabellfri Compact får en ovillkorlig Float32-skrivning och direkt återläsning av samma skalära plats bli en enda fst dword. Skriv alltid det avrundade värdet till minnet för senare läsare och nästa sample. Endast den direkta läsningen får fortsätta med x87-värdet. Behåll stackdjupet efter paret. Kräv samma säkra mönster i varje anrop av en delad rutin, även om platsnumren varierar. Avstå vid alternativ ingång till läsningen, olika adresser, villkorad vidarekoppling, heltal, faslagring eller osäkerhet. Ändra inte Strict, editor, fasta VM-rutiner eller andra exportvägar.

### 87.2 – Verifiering
Testa genererad kod för positiva och blockerade fall samt Win32-ljud där det kvarvarande värdet har högre precision men nästa sample läser avrundat tillstånd. Verifiera fortsatt bitidentisk packning mot respektive läges snabbexport enligt §85.2. Jämför Fluxerator-shared 44,1 kHz före och efter med hela Compact-renderingen, Strict ASM, sektionsstorlekar och Crinkler.

## 88 – Direkta minnesoperander i x87-aritmetik

### 88.1 – Instruktionsval
Vid generering av skriptade CODE_-rutiner i tabellfri Strict och Compact ska en direkt följd av fld dword [adress] och faddp, fsubp, fmulp eller fdivp med st1, st0 använda motsvarande fadd, fsub, fmul eller fdiv med samma minnesoperand. Minnesvärdet är högeroperand. Bevara samtliga avrundningar, minnesläsningens bredd, operandordning, resultat och slutligt stackdjup. Välj instruktionerna på strukturerade noder före dispatchlayout och blockskydd enligt §83. Ingen textomskrivning. Avstå vid mellanliggande etikett eller annan nod, annan operandtyp, bredd, registerordning eller operation. Ändra inte VMOP_, fasta rutiner, datakodning eller editorn.

Snabb ASM använder direkta operander. Vid packning ska även tidigare separata laddningar kunna tävla när resultatet skiljer sig i ASM. Prova dem för samma läge och CALL/RET-layout med bevarat blockskydd enligt §83.3. Behåll snabbexporten som ljudreferens och välj efter faktisk packad storlek och bitidentisk PCM.

### 88.2 – Verifiering
Testa alla fyra räknesätt och blockerade fall. Verifiera operandordning med Win32 och bevarad precision i båda lägen. Jämför Snabb ASM för Fluxerator-shared 44,1 kHz före och efter med bitidentisk helrendering per läge, sektionsstorlekar och Crinkler enligt tidigare mätmetod. Behåll packningens krav enligt §85.2.

## 89 – Exakt parameterkodning med steg 1/64

### 89.1 – Signerad byte och dubblering
Utöka de kompakta Float32-kolumnerna i §51.2 med signerad byte k för värden k/64, −128 ≤ k ≤ 127. Återanvänd befintlig normalisering k/128 och dubblera ST0 med fadd st0, st0 utan extra register, tabell eller konstant. Prova detta generellt för delade skriptdefinitioner i Strict och Compact. Prioritera befintlig direktkodning när den räcker och bevara delning av identiska bytekolumner. Kräv bitexakt återgivning för varje instans, inklusive nollans tecken. Använd befintlig reservväg när något värde inte kan återges exakt. Ändra inte editorns parametrar, DSP-källor eller fasta VM-rutiner.

### 89.2 – Verifiering
Testa hela byteintervallet, båda tecknen på ett, kolumndelning, tidigare direktkodning och blockerade fall. Jämför Snabb ASM för Fluxerator-shared 44,1 kHz före och efter med bitidentisk Win32-rendering i respektive läge. Redovisa berörda noder, faktisk operandbredd, kod, data och Crinkler-storlek. Behåll packningens ljudkontroll enligt §85.2.

## 90 – Gemensam bas för normaliserade parametrar

### 90.1 – Register och adresser
I tabellfri Strict och Compact ska skriptade rutiner med upprepade läsningar ur normaliseringsspegeln kunna beräkna sin pekare en gång per anrop. Använd strukturerade ASM-noder före dispatchlayout enligt §83. Utgå från aktuellt ESI och läs samma signerade byte delad med 128 via spegeln, med samma parameterindex och precision. Bevara råa parametrar, arraybas, stackar, anropskontrakt, kontrollflöde, hjälprutiner och fasta VM-instruktioner. Välj ett säkert register eller avstå. Behåll tidigare läsningar vid osäkerhet, enstaka läsning eller när den beräknade kodvinsten inte täcker pekarens kostnad. Ändra inte normalisering i editor eller andra exportvägar.

Vid packning ska även den tidigare adresseringen med separat beräkning per läsning kunna tävla med och utan direkta x87-minnesoperander. Skapa bara avvikande varianter. Behåll snabbexportens referens och kontrollera den skyddade layouten innan alternativet används.

### 90.2 – Verifiering
Testa korta och breda offset, registerkonflikter, hjälpanrop, hopp, stackbalans och skyddade block. Verifiera bitidentisk Win32-rendering i båda lägen före och efter på Fluxerator-shared 44,1 kHz. Redovisa använda register, antal läsningar, kod, data, BSS och Crinkler med samma metod som §89. Behåll ljudverifiering och skydd vid packning enligt §83, §85 och §88.

## 91. Delade parametriserade DSP-uttryck

Pröva delning inom en skriptad CODE-rutin med argument på x87-stacken. Jämför separat gemensam avrundad multiplikation följd av exp2 och gemensam maxberäkning. Bevara instansläsningar, modulering, förberäknade värden, jämförelser, avrundning och stackkontrakt. VMOP och dispatch ska vara oförändrade. Mät kod, data och packad storlek mot samma precisionsläge och kontrollera hela PCM bitvis för kandidater som går vidare. Behåll referensen vid utebliven packvinst.

## 92. Exponentiella parameterkolumner

I countdown får en varierande Float32-kolumn som saknar enklare bytekodning återges med en byte k i 0…127 per instans och exp2(−24 × k/128). Välj bara när samtliga värden återges bitexakt som Float32, rutinen redan använder exp2, minst åtta instanser finns och varje läsning har plats för två x87-register. Annars behåll befintlig kodning. Samma krav på Float32-resultat gäller i Compact. Bevara befintliga delade kolumner och använd inga nodnamn. Mät kod, data, Crinkler och bitidentisk helrendering mot respektive referensläge.

## 93. Utvärdering av x87-precision

Jämför Strict och Compact med 24, 53 och 64 signifikanta bitar utan onödiga mellanavrundningar samt ett försök helt utan FLDCW. Bevara avsikten med fract för negativa värden. Mät kod, packad storlek, renderingstid och avvikelser mot faktisk JIT på samma låt. Tillåt avvikande PCM i försöket. Ändra inga standardlägen eller ordinarie verifieringskrav.

## 94. Naturlig x87-precision i exporten

Överordnat mål för exporten är minsta möjliga packade spelare för användarens egna skriptnoder och fabriksnoder på samma villkor. Ljudskillnader utreds separat.

Ersätter tidigare krav på Strict som standard, precisionsval i editor och CLI samt Float32-mellanavrundning i Extended enligt bland annat §51, §85 och §92. Använd full x87-precision i snabbexport, packning och deras reservvägar. Ta bort valet mellan Strict och Compact i exportdialogen. Acceptera --compact som kompatibelt alias. Behåll explicit Float32 endast som intern jämförelsereferens för tester och mätningar. JIT och referens-VM är oförändrade. Minsta fungerande packade fil vinner. Kontrollera att renderingen slutförs med rätt längd, ändliga sampel och inte förlorar allt ljud från en hörbar referens. Inga krav på bitidentisk PCM eller spektrumlikhet. Detta ersätter äldre krav på ljudlikhet vid packning.

Utelämna framtvingade Float32-avrundningar av aritmetiska mellanresultat inklusive potens- och exponentialavkodning och argumentet till fract. Behåll Float32 för lagrat tillstånd, parametrar, ljudutgång och andra nödvändiga minnesgränser. Bevara uttrycklig round, floor, trunc, heltals- och fassemantik samt x87-stackens gräns. Kontrollera genererad ASM, packning och helrendering. Avvikelse mot JIT är tillåten.

## 95. Kompakta villkor och FCMOV

Generera min och max i x87-exportens Extended-kod med FUCOMI, FCMOV och FSTP utan hopp, extra register eller temporär lagring. Vänster operand vinner vid lika tal. För oordnade operander tillåts x87-flaggornas direkta val, höger för min och vänster för max. Behåll explicit jämförelsesemantik i övrigt. Testa båda operandordningarna och lika värden.

Jämför gate och trigger direkt som heltal vid gren på likhet eller olikhet med fast noll eller ett. Kräv samma värde i alla instanser och ingen alternativ ingång i den ersatta följden. Återanvänd jämförelseflaggor efter min eller max när gränsen och stackkontraktet är bevisade och inga mellanliggande instruktioner stör. Testa gränspassager i båda riktningarna. Ändra bara skriptad kod. Mät maskinkod och packad storlek enligt §94.

## 96. EBX-bas för globaler och konstanter

I tabellfri Extended får skriptnoder använda korta EBX-relativa adresser till ramens värden och projektminnet. Samla ofta lästa värden nära scratch och literalpool. Bevara lane- och ackumulatorordning, slumptillstånd, initialvärden och nollställning vid varje rendering. Lämna osäkra adresser och stora avstånd oförändrade. Mät kod, data och packad storlek mot föregående fas. Prioritera packad storlek enligt §94.

## 97. Heltalsoperationer och booleska uttryck

Skriptblock får dela nolladdningar, använda INC och DEC vid bevisade heltalssteg med döda flaggor samt använda heltal direkt för booleska uttryck. Båda tecknen på noll ska vara falska. Bevara stackbalans, levande register och skyddade block. Behåll tidigare kod som storleksalternativ där det behövs.

## 98. Kanoniska instruktioner och register

I skript med direkta minnesoperander får exporten placera en läst flyttalskonstant sist i addition och multiplikation över ett rent deluttryck. Behåll beräkningsordningen i deluttrycket. Använd enhetliga register för parameterbas och slotindex där livslängden tillåter det. Rör aldrig skyddad kod. Behåll separat laddning som packningsalternativ.

## 99. Gemensam nodprolog och registerskydd

Flera skriptrutiner får dela beräkningen av normaliseringsbasen i ECX efter fullständig opkodhämtning i både delad och sammanhängande ström. En ensam läsning utan spegel får inte skapa någon bas. Undvik registerbackup när ECX är ledigt. Vid konflikt ska EBP som bär arraypekaren bevaras eller lokal kod användas. Låt VMOP och nedräkningen vara skyddade och behåll lokala alternativ vid packning.

## 100. Round down och kompakta matematikfunktioner

Win32-export i Extended använder fast round down med full x87-precision under renderingen och återställer värdens tillstånd. JIT och intern Float32-referens behåller sina lägen. Behåll explicit round, int, heltalsdivision, afract och heltalsfas med respektive konverteringsregel. Sänk sin i radianer direkt till FSIN i dess normala område, floor till FRNDINT och fract till x − floor(x). Använd kompakt exp2 med F2XM1 för vanliga ändliga argument. Utelämna specialvägar för extrema argument i sin och exp2. Tillåt inline och delad kod för fract och exp2 utan stacköverskridande. Skydda VMOP. Mät storlek enligt §94 utan sökning över avrundningslägen.

## 101. Floatfas i fabriksoscillatorn

Nya Osc och LFO använder float i varv och phase = fract(phase + freq * DT) före avläsning. Detta ersätter kravet på heltalsfas för fabriks-Osc i §6. Behåll §5:s reglage, lägen, vågformer, Global, startfas, slumputtag och S&H. Fasmodulation påverkar bara avläsningen. Sinus får använda den periodiska vinkeln direkt. Verifiera upprepade omslag med f32, negativ modulation, vågbyte och slumpordning samt mät samma startpatch före och efter. När alla slumputtag är oanvända får en multiplikation med noll elimineras före fract som tar bort tecknet på noll. Bevara uttryckligt sparad DSP, inklusive tidigare Global Osc, och heltalsfunktionerna för andra noder och egna skript.

## 102. Frekvensordnade val i skriptnoder

I tabellfri Extended ska täta, slutna flerval med statiska och ömsesidigt uteslutande instansval kunna få en enda byte med exportlokala ID:n från 1, vanligaste utfallet först. Vid lika antal används källordning. Läs en gång och använd DEC EAX för grenval. Vik fasta och otillgängliga alternativ enligt §55. Bevara dynamiska val, default, sidoeffekter och gemensam fortsättning. Behåll ordinarie kod när andra ingångar, delade bitfält eller register gör omskrivningen osäker. Låt rena grenar avslutas direkt med RET när det är säkert, med korrekt pekarsteg och registerskydd. Återanvänd ett sparat x87-värde vid avläsning i alla grenar när stackkontraktet medger det. Sänk multiplikation med två till dubblering och använd kompakta x87-konstanter när säkert. Inga nodnamn eller ändringar av VMOP. Verifiera med olika skript och mät storlek enligt §94. Vid packning ska tidigare väljarkod och literalpool kunna tävla med de nya i samma länkarläge. Behåll minsta fungerande fil.

## 103. Direkt heltalskod i skriptnoder

I tabellfri Extended ska enkla skalära heltalstilldelningar, addition, subtraktion, multiplikation och direkta jämförelsegrenar kunna använda x86-heltalsinstruktioner utan omväg via x87. Omfatta två lokala heltal och heltalskonstanter, inklusive varierande instansvärden vid loopjämförelser. Bevara 32-bitars omslag, signerade jämförelser, operandordning, alias, sidoeffekter, patchström och inkommande signalstack. Avstå vid alternativa ingångar inuti uttrycket, okända bindningar eller osäkra typer. Ändra inte VMOP, JIT, division, fasoperationer eller arraygränser. Inga nodspecifika regler.

Verifiera genererad kod, negativa tal, gränsvärden, delade instanser och osäkra fall. Mät kod, data, packad storlek och helrendering enligt §94.

## 104. Intervallanalys för arrayindex

I tabellfri Extended får skriptade arrayläsningar och skrivningar utelämna gränskontrollen när exportern bevisar att hela indexintervallet ligger inom arrayen i varje instans. Stöd räknade loopar med nollstart och fast gräns samt säkra konstanta index och heltalsförskjutningar. Analysera varje åtkomst för sig. Bevara ordning, adressbas, typ och stackeffekt inklusive vid skrivning. Ändra inte VMOP eller editor.

Behåll ordinarie kontroll vid osäkerhet, möjlig negativ eller för stor position, obestyrkt omslag, ändrad räknare eller ingång som kringgår initiering. Läsning utanför ger noll och skrivning utanför ignoreras. Verifiera gränser, delade instanser, läsning och skrivning i ASM och Win32. Mät kod, data och packad helrendering enligt §94.

## 105. Registeråteranvändning för heltal och index

I tabellfri Extended ska skriptade noder kunna hålla lokala heltalsvärden och arrayindex i CPU-register över flera instruktioner. Undvik återläsning efter lagring och onödig transport via x87 vid heltalskopiering och vid läsning och skrivning med samma index. Bevara synliga skrivningar, operandordning, gränskontroller enligt §104, basadresser, 32-bitars omslag, levande register, flaggor och signalstack. Avstå vid osäkra alias, alternativa ingångar eller okända sidoeffekter. Ändra inte VMOP eller editor. Inga nodspecifika regler.

Verifiera registerlivslängd, delregister, hopp, alias och index i ASM samt Win32. Mät kod, data och packad helrendering enligt §94.

## 106. Implicit slotadress i patchströmmen

Vid packning av tabellfri Extended får en separat layout för sammanhållen ström med anrop och RET koda en fristående VMOP_FSTO eller VMOP_FLD med slotadressen direkt i opkodsbyten. Som undantag från §82.1 får den valda instruktionen ett intervall efter övriga frekvensordnade ID:n. Behåll END som noll. Avkoda med DEC-kedjan och använd resterande värde som slot utan separat operandläsning. Bevara ordning, signalstack, slotadress, parametrar, ingångar och slut för varje patch och delström. Räkna om storlekar, prefix och adresser innan layouten skyddas enligt §83. Ingen efterhandsändring av Frozen.

Kräv att hela intervallet ryms utan breda ID:n eller kollisioner. Avstå vid delad rutinsvans, fel operandbredd eller osäkerhet. Behåll vanliga och delade strömmar. Jämför faktisk Crinkler-storlek och låt minsta fungerande fil vinna. Verifiera gränser, räknare, återgång till normal kodning och Win32-rendering. Mät kod, data och packad helrendering enligt §94.

## 107. Gemensam normalisering

För nya deklarationer enligt §73 gäller uparam 0…128 med DSP-värde råvärde / 128 och nparam −64…64 med råvärde / 64. Detta ersätter hundradelar. Båda har 129 nivåer och exakta ändpunkter. Smalare range ändrar inte divisorn. Default, preset och raw använder heltalssteg, val är DSP-värdet. Behåll avrundning av halva steg från noll, klippning, absolut param, äldre hakparentessyntax och velocity enligt §2. Uppdatera fabriksnoder, format och hjälp. Kontrollera alla nivåer, gränser och mittpunkter, smalare intervall, VM, JIT och export. Tidigare Early Access-låtar behöver inte migreras.

## 108. Cellformat med OFF 255

I notspår betyder 0 tom cell, 1…120 ton och 255 OFF. Avvisa övriga notkoder. Bevara velocity enligt §2. Använd samma koder genom fil, redigering, uppspelning och export, med förlustfri intern omkodning tillåten. Reservera Value-formatet i §111 separat per spårtyp. Verifiera särskilt att 121 inte tolkas som OFF, att tomt och OFF skiljs åt och att release fungerar i spelaren.

## 109. Skrivskyddade DSP-variabler

Reservera $ för inbyggda variabler. I Voice finns $note (heltal, spelad ton), $velocity (normaliserad), $gate och $trigger (0 eller 1 enligt tidigare gate och trigger), $frequency (Hz, A4 = not 58 = 440 Hz) och $rate ($frequency / SR). De kräver ingen deklaration. Avvisa okända namn, skrivning och användning i fel kontext. Vanliga namn som note och value ska kunna samexistera. Ersätt nin, vin och gtin i ny kod, fabriksnoder och hjälp. Äldre deklarationer får läsas som kompatibilitetssyntax. Behåll PI, TAU, SR, DT och BPM utan $. Kontrollera typning, kontext, stämning, trigger och ljudväg i VM, JIT och export.

## 110. Transport och låtkonstanter

Tillgängliga för alla nodtyper. RPB, SONGLEN, PATLEN, LINELEN och SAMPLELEN anger rader per slag, antal sekvenspositioner, rader per pattern, totalt radantal respektive totalt antal sample per kanal. Nollbaserade heltal $sample, $songpos, $pat, $patpos och $line anger sampleposition, sekvensposition, faktiskt pattern-ID, rad inom pattern och absolut rad. $line = $songpos * PATLEN + $patpos. Flyttal $time = $sample / SR, $rowphase i [0,1) räknad mellan verkliga radgränser, $beat = ($line + $rowphase) / RPB och $progress från 0 på första till 1 på sista samplet (0 vid högst ett sample). Stillastående fristående förhandslyssning får använda nollposition. Transporten ska följa start, omstart, hopp och upprepade patterns. Exportens interna blockindelning får inte ändra positionerna. Kontrollera radgränser, olika längder och upprepade pattern-ID:n i editor och export.

## 111. Note Track och Value Track

Note är standard. Spårtypen bestämmer tolkning, inmatning och visning i trackern. Value har en enda värdekolumn med heltal 0…128. Tom cell (kod 0) håller värdet, kod 1…129 anger värde 0…128, 255 återställer till noll och stänger gate. Övriga koder avvisas. Skydda data vid typbyte och bevara spårtyp vid sparning, laddning och spårredigering. Value har en egen styrpatch i samma grafeditor och DSP-språk utan röstfördelning. $value är värdet delat med 128, $gate är aktiv efter ett värde och $trigger är ett sample vid varje nytt värde även vid upprepning. Startläge noll. Ingen automatisk interpolation. Kör Value före Note oavsett visuell placering, sedan FX. Verifiera håll, upprepning, reset, uppspelning, redigering och filformat.

## 112. Publicerade styrsignaler och Track Input

Value-patchar kan publicera flera namngivna signaler från DSP-grafen. En generell Track Input ger andra patchar tillgång till vald signal från valt spår samma sample. Bevara bindningar vid namnändring och spårinfogning. Hantera borttagna källor utan att oavsiktligt välja en annan signal. Avvisa cykliska beroenden. Verifiera flera utgångar, mottagare, spårordning, sparning och laddning samt användning i instrument och FX.

## 113. Specialisering av transport och styrspår

Kompilera samma funktionalitet till Win32-spelaren. Vik låtkonstanter och generera bara de dynamiska variabler och styrsignaler som används. Ta bort oanvända Value-spår och beräkningar när sidoeffekter tillåter det. Låtar utan nya funktioner ska inte betala för dem i exporterad kod eller data. Verifiera med och utan transport, flera styrsignaler och upprepade patterns. Mät kod, data, Crinkler och helrendering enligt §94. Prioritera minsta fungerande fil.

## 114. Storleksgranskning och onödig exportkod

Mät kod, data och packad storlek enligt §94. Använd Crinklers rapport för att skilja stora packade poster från stora råa sektioner. Behåll fungerande alternativ vid osäkerhet. Inga namnberoende optimeringar eller ändringar av skyddade VM-instruktioner.

Utöka §103 för skalära heltal i projektminnet. Använd direkt heltalskod vid bevisat gemensamma adresser och typer, med samma 32-bitars omslag, skrivningar och stackeffekt som för lokala heltal. Bevara ordning, alias och alternativa ingångar. I Extended får kombinerade booleska grenar använda en rå heltalsbyte direkt vid nolltest av logiskt ELLER med en boolesk ramflagga. Bevara levande register och avstå vid andra användningar. Vid direkt läsning av ett lagrat f32-värde får Extended nolltesta bitmönstret utan teckenbit, även vid logiskt ELLER med en ramflagga. Båda nollorna är falska, alla andra bitmönster sanna. Ett numeriskt booleskt resultat ska fortfarande vara exakt 0 eller 1. Behåll x87-testet för beräknade mellanresultat. Utelämna hjälprutinen när sista anropet försvinner.

För §113 ska en Value-patch som läser $value inte kräva velocity-data i notspår. Ljudutgångar och aktivitet i Value är inte i sig observerbara. Ta bort deras beroenden när de inte behövs för historik, publicering, delade definitioner eller andra sidoeffekter. Bevara slumptalens ordning och projektminne. Verifiera med oanslutna mottagare, blandade patchar och helrendering på Win32.

## 115. Floatfas i hela DSP-språket

Ersätter kraven på heltalsfas och afract i §§5–7, 100 och 101. Ta bort de inbyggda funktionerna phaseadd, phasefloat, phasesin, phasesaw, phasesquare, phasetri och afract, inklusive deras IR, VM-, JIT- och exportkod. Vanliga heltal, bitoperationer, sin i radianer och fract enligt §100 finns kvar. Skript som anropar borttagna funktioner utan egen definition ska få ett tydligt kompileringsfel. Ingen automatisk omskrivning av användarens sparade filer.

Fabriksnoder använder float i varv och fract(fas + steg) för omslag. Använd sin(TAU * fas) eller vanlig aritmetik för avläsning. Bevara vågformernas polaritet, modulation, reglage, frekvens och ordning på slumputtag. FM-modulation ändrar bara avläsningen. Kontrollera aktiva fabriksnoder, negativa steg, omslag, delad export och Win32. Äldre mallar med heltalsfas behöver inte längre kunna laddas. Verifiera att skript utan dessa funktioner inte drar med sig någon faskod och jämför Fluxerator-shared enligt §94.

## 116. Kompakt spelare och implicit sektionsminne

Pröva en mindre packningskandidat i Extended för en röst per spår, en enda stereomaster, vanliga notspår utan lagrad velocity, utan andra ingångar, Global, historik, transportberoenden, Value, återkoppling eller annan layout som kräver generell routing. Inga låtnamn eller fasta låtdata i exportern. Spela alla spår i ordning. Behåll gate, trigger, aktiv röst, OFF, notbyte, patchval, projektminne, slumptal, effektsvans och exakt sampleantal. Den separata spårmixen kan ersättas med direkt summering i masterns stereopar. Uteslut icke-ändliga värden per kanal enligt §4. Hoppa över tysta inaktiva röster. Utelämna destinationsfält som alltid är noll. Styrfält som verkligen läses i master ska ha samma värden som i ordinarie spelare.

Sektionernas basadresser får beräknas med en gemensam stride när storlekar, startvärden och minnesgränser är bevisade. Begränsa extra BSS till högst 16 MiB och den totala spelaren till ordinarie Win32-gränser. En fraktionsackumulator med carry får ersätta rationell radlängd endast när alla radgränser i hela låten bevisligen är exakta. Annars behåll vanlig väg. Testa också olika layout för patchoperander och kortare x87-kod där det är säkert. Skydda statiska VM-instruktioner enligt §83. Behåll ordinarie kandidater och välj minsta fungerande EXE enligt §94. Testa positivt och avvisat fall, exakt timing, delade patchar, initialvärden, nollställning och faktisk Win32-rendering. Mät kod, data, BSS och Crinkler med samma verktyg som §114.

## 117. Kompakt fältordning och heltalsvägar i DSP

För Extended får en separat packningskandidat ordna rena enbytesfält i skriptade noders instansposter efter stigande största råbyte, stabilt vid lika värden. Bevisa bredd och läspositioner. Flytta samma kolumner för alla instanser och anpassa såväl råa som normaliserade läsningar före kodning och frysning. Behåll ordinarie layout. Avstå vid breda fält, okända läsningar, förskjuten bas, blandade postlängder eller osäkerhet. Ändra aldrig statiska VM-instruktioner.

Förkorta jämförelse med ±0 direkt från lagrad float i en villkorsgren med bibehållna NaN-regler. Sänk bevisat säker heltalslagring av typen array[i] = j + 1 direkt till heltal, med 32-bitars omslag och bevarade register, arraybaser, läsordning och gränser. Avstå vid osäkra typer, adresser eller alternativa ingångar. Testa säkra och blockerade fall, delade instanser, normaliserade och råa byte, Win32 och full längd enligt §94. Jämför rå och packad storlek enligt §114.

## 118. Implicita adresser i patchströmmen

Kartlägg adressbyte skilt från opkoder, styrfält och reglage i §117. Räkna redan inbakade slotadresser separat. Jämför minst två sätt att minska adresskostnaden. Mät patchström, maskinkod, initierade data, BSS och hel packad spelare med samma underlag som §114. Redovisa också negativa resultat.

Vid packning av Extended får en separat kandidat ordna om använda skalära slotar per patch så att motsvarande operander hos delade skript kan få samma fasta adress eller avstånd till en gemensam bas. Härled ordningen ur verkliga anrop och åtkomster. Alla användningar av samma slot ska få samma nya adress i patchen och olika slotar ska förbli åtskilda. Bevara startvärden, beständigt tillstånd, signaler, återkoppling, aktivitet, arraygränser, separata röster och patchinträden. Uppdatera läsare, skrivare, räknare och VM-operander tillsammans före kodning och frysning. Utelämna en operand bara när samma adress eller relativa avstånd är bevisat för samtliga berörda instanser. Behåll explicit adressering vid konflikt eller osäkerhet. Inga namnberoenden, ändringar i skyddade block enligt §83 eller krav på nya skriptkommandon.

Behåll tidigare kandidater, snabbexport och intern Float32-referens. Begränsa extra packningsarbete och välj minsta fungerande EXE enligt §94. Testa determinism, skilda slotordningar, återanvända definitioner med flera anrop, konflikter, startvärden och verklig Win32-rendering. Verifiera med syntetiska patchar utan lokala låtfiler i testerna.

## 119. Löpande bas för privat skriptminne

Undersök kostnaden för FST:s adressfält med §118 som bas. Prova att härleda privat skalärt minne från en löpande bas, exempelvis den redan framräknade positionen i patchströmmens spegel. Jämför med separat lagring och med att återanvända oanvända operandbitar för lägesval. Mät både enskilda alternativ och hela den packade spelaren enligt §94 och §114. Inför bara generella förbättringar för skript och behåll tidigare kandidater vid osäkerhet.

Vid packning av Extended får en kandidat använda en spegelplats som privat tillstånd om dess initiala bitmönster är bevisat korrekt och den aldrig behövs för normaliserade läsningar. Råa patchdata ska förbli oförändrade under spelning. Bevisa att tillståndets samtliga nåbara läsningar och skrivningar avser samma isolerade anrop, att inga andra användare, röster, spår, delade patchströmmar eller återställningar kan påverka det och att ny rendering initierar minnet igen. Bevara ordning, signalstack, sidovägar, trigger, återkoppling och övrigt minne. Avstå vid okända åtkomster eller delning som inte kan uteslutas.

Ett styrfält får kodas om eller delas med en adress om alla nåbara tester och adresser ger samma resultat. Uppdatera läsningar, förskjutningar, kod och ström tillsammans före frysning. Skydda statiska VM-block enligt §83. Oförändrad snabbexport, Float32-referens och DSP-syntax. Håll §46.2:s länkningsbudget och välj minsta fungerande EXE enligt §94. Testa säkra och avvisade fall, flera anrop, alias, skilda startvärden, delade strömmar samt rendering på Win32 med syntetiska skript.

## 120. Kompakt kod för loopar och vågformer

Undersök DLL och VCO i §119 var för sig. Mät kostnaden för reglage, styrfält och avkodning. Jämför ändringar var för sig och tillsammans på maskinkod, data, BSS och hel Crinkler-packad spelare enligt §114. Inför bara generella förbättringar för skript, oberoende av namn, tabellvärden och låt. Behåll statiska VM-block enligt §83, DSP-syntax, Float32-referens och länkningsbudget. Välj minsta fungerande spelare enligt §94.

I Extended får en loop med en inledande gränskontroll använda en snävare gräns per instans. Bevisa initiering, räknarsteg, dominans och samtliga möjliga index utan omslag. Utelämna en kontroll mot en konstant tabell bara om samtliga nåbara index respektive värden uppfyller villkoret för varje anrop av den delade rutinen. Bevara dynamiska kontroller vid osäkerhet. Ta bara bort döda mellanlagringar när de saknar andra läsare och observerbara effekter.

Identiska avslutande lagringar får delas vid en gemensam fortsättning när alla vägar, även genom hoppkedjor och direkt genomgång, har samma destination och stackkontrakt. Bevara minne, register, x87-djup och alternativa ingångar. Avstå vid ofullständigt bevis. Testa säkra och avvisade fall med syntetiska skript, flera instanser, alternativa hopp, gränsvärden och verklig Win32-rendering.

## 121. Kortare loopar och säkra buffertindex

Förkorta skriptade loopar och buffertåtkomster i Extended. Utgå från §120 och mät ingreppen var för sig och tillsammans enligt §94 och §114. Jämför samma låt och verktyg. Behåll statiska VM-block, DSP-syntax, Float32-referens och länkningsbudget. Inga antaganden om nodnamn eller låt.

En nollstartad räknare med steget ett får använda en positiv instansgräns i slutet av loopen när det inledande villkoret annars hoppar direkt till nästa iteration. Bevisa att inga effekter försvinner, att inga andra ingångar finns, att gränsen ryms i den ursprungliga loopen och att räknarens slutvärde inte observeras. Jämförelse med enbart lågbyten kräver att alla jämförda värden inklusive slutvärdet ryms exakt. Avstå vid osäkerhet i någon instans.

Bevisa varje dynamiskt index separat enligt §104. För en beständig heltalsposition krävs bevis för startvärdet och alla möjliga skrivningar över samtliga iterationer och sample. Bevara både undre och övre gräns vid osäkerhet. En bevisad övre gräns utan omslag får kombineras med en dynamisk teckenkontroll av den färdiga summan. Ett negativt delindex kan ge en giltig adress efter addition. Anta inget om tecknet på en avrundad modulation. Bevara noll vid ogiltig läsning och utebliven skrivning vid ogiltig adress.

Grenar som producerar samma nollvärde får dela kod. Ett temporärt heltal får stanna i register när alla läsningar och skrivningar är kända och register, flaggor, minne och stackeffekt bevaras vid fortsatt körning. Testa syntetiska skript med olika instansgränser, ogiltiga värden, alternativa hopp, observerbart tillstånd, omslag och upprepade sample på Win32. Redovisa även storleksprov som inte införs.

## 122. Variabla heltalsloopar i DSP

Utöka §6 med `for i in m..n step o { ... }`. Start, slut och steg är int-uttryck. Utan step är steget 1. Ordet step är kontextuellt och får fortfarande användas som namn. Utvärdera uttrycken en gång i källordning när loopen nås, även om den får noll varv. Ändringar i kroppen påverkar inte de sparade gränserna eller steget. Räknaren är en skrivskyddad lokal int bara i kroppen. Nästlade loopar får läsa yttre räknare.

Vid positivt steg körs kroppen medan i < n och vid negativt medan i > n. Slutvärdet ingår aldrig. Avvisa konstant steg 0. Dynamiskt steg 0 ger noll varv. Avsluta före ett räknarsteg som skulle slå runt i32. Behåll heltalsprecisionen även över 2²⁴. För konstanta heltalsintervall räknas antalet varv med bred aritmetik. Avvisa antal över i32::MAX. Behåll befintlig arbetsbudget och den kompakta formen för 0..literal med steg 1.

Dynamiska intervall kör högst 4096 varv per inträde. Avsluta direkt när villkoret blir falskt. Använd en lägre bevisad övre gräns där den är känd, särskilt vid 0..heltalsparameter. Ta med värsta antalet varv i den befintliga arbetsbudgeten före uppspelning. Ingen allokering i sampleloopen. Kopiera aldrig loopkroppen för varje varv.

Referens-VM, JIT, stackspelare och Win32-export ska följa samma loopregler. Specialisera konstanta intervall och återanvänd §121 för bevisat positiva korta instansgränser när det är säkert. Bevara en rutin per definition och statiska VM-block. Uppdatera svensk DSP-hjälp. Testa riktning, tomma intervall, nollsteg, gränsfall för heltal och budget, räckvidd, nästling, sidoeffekter och delade instanser inklusive verklig Win32-rendering. Kontrollera storleken för oförändrad §121-låt och jämför en provvariant med direkt parametergräns i DLL enligt §94.

## 123. Instruktionsanalys av Crinklers storleksrapport

Utgå från §20, §94, §114 och §122. Förklara storleksskillnaden mellan den packade Fluxerator-shared och den lokala ursprungliga 4klang-versionen med samma Win32-värd, NASM, länkalternativ och bibliotek. Återbygg båda med rapport och verifiera faktisk filstorlek. Redovisa inställningar, eventuella skillnader mot tidigare resultat och hur mätningen kan upprepas med egna lokala indata. Ändra inte spelare, exportval, skript eller låtfiler.

Läs Crinkler 3.0b:s HTML som data utan att köra skript. Gör en reproducerbar uppdelning per rapporterad instruktion med adress, längd, läsbar instruktion och uppskattat packat bidrag från rapportens kumulativa bitmått och precision. Hantera förskjuten start, lokala etiketter, nästlade rader, inbäddade konstanter och gränser mellan rutiner. Summera före avrundning. Undvik dubbelräkning mellan instruktioner, symboler och sektioner. Kontrollera täckning och avvisa ofullständiga eller motstridiga underlag. Använd syntetiska tester som kan köras utan externa rapporter, låtar eller Windows-verktyg.

Skilj kod, initierade data, reserverat minne och den del av filstorleken som rapportens bitmått inte fördelar. Stäm av mot hela EXE-filen. Jämför skriptrutiner med motsvarande 4klang-funktioner inklusive delrutiner, VM och dispatch, sequencer, värd, patchar, parametrar och mönster. Visa de dyraste instruktionerna och återkommande instruktionsgrupperna samt förklara osäkerheter i jämförelsen. Rangordna konkreta generella optimeringsförsök efter mätningen. Ett tillskrivet bidrag är ingen garanterad besparing. Inga ändringar av kodgenereringen i denna analys.

## 124. Längre registerlivslängder i skriptad DSP

Utgå från §123. I tabellfri Extended får skriptade CODE-rutiner återanvända heltal, index och x87-värden över flera instruktioner. Minska minnestrafik och överflödiga stackoperationer. Vid sammanflöden måste alla inkommande vägar ge det värde som används. Behåll synliga skrivningar, återkoppling, basadresser, gränskontroller, levande register och flaggor. Bevara heltalsomslag, operandordning för subtraktion och division, x87-stackens in- och utgående värden och dess åttaregistergräns. Mellanresultat får behålla utökad precision enligt §94. Lagrad data ska ha rätt format.

Kräv bevis för livslängd, oförändrad adress och frånvaro av störande alias. Avstå vid okända effekter, otillräckligt stackutrymme eller alternativa ingångar som bryter beviset. Använd strukturerade instruktioner enligt §83. Ändra inte VMOP, JIT, Float32-referens, skript eller låtfiler. Inga regler beroende av nodnamn eller låt.

Verifiera med syntetiska skript och ASM-prov för raka uttryck, villkor, alternativa ingångar, alias, delregister, kvarstående tillstånd och stackdjup. Kör verklig Win32-rendering. Mät heltals- och x87-försök separat och tillsammans mot samma §123-bas, inklusive DLL, ENV, kod, data, BSS och Crinkler-packad hel spelare. Behåll bara generella förbättringar som motiveras av packad storlek. Redovisa även negativa resultat. Håll §46.2:s länkningsbudget och helrendera enligt §94.

## 125. Separata opkoder och operandkolumner

Utgå från den blandade patchströmmen i §124. Jämför på samma underlag med separata opkoder och operander i anropsordning samt med operander grupperade fältvis över flera anrop. Jämför med samma inbakade slotadresser när de används. Redovisa avkodarens kostnad inklusive pekare, metadata och eventuellt arbetsminne. Mät kod, initierade data, BSS, patchström och verklig Crinkler-packad spelare med samma länkalternativ. Skilj uppskattade bidrag från faktisk filstorlek.

Bygg alternativen från strukturerade instruktioner och operandbyte före frysning enligt §83. Bevara varje opkod och operand i rätt anrop, även varierande längder, inbakade adresser, slutmarkörer, patchgränser och eventuella prefix. Bevara normalisering, §119:s privata tillstånd, signalstack, exekveringsordning och en rutin per definition. Vid avkodning till arbetsminne ska hela den ursprungliga byteföljden återskapas före normalisering och vid varje ny rendering. Ingen ändring av skyddade block, snabbexport, Float32, JIT, skript eller låtar. Avstå vid osäkra gränser eller bredder som inte stöds. Inga namn- eller låtberoende genvägar.

Testa syntetiska strömmar med flera definitioner och instanser, varierande operandantal, tomma fält, gränsfall och avvisade format. Kontrollera återställning och verklig upprepad Win32-rendering. Behåll den blandade kandidaten. Inför bara verifierade storleksvinster i den ordinarie sökningen med bibehållen budget enligt §46.2 och helrendering enligt §94. Om försöken förlorar, behåll en reproducerbar separat mätväg med tester och redovisa resultaten.

## 126. Kompakt initiering av Win32-spelaren

Utgå från den blandade vinnaren i §124–125. Mät nollställning, normaliseringsspegel, literalpool med kopiering och glesa initialvärden var för sig och tillsammans. Jämför direkta skrivningar, sammanhängande fyllningar och en gemensam slinga med data för glesa skrivningar. Räkna även tabeller, ändrad sektionsplacering, BSS och hela den Crinkler-packade spelaren enligt §114. Redovisa negativa resultat. Behåll basalternativet och inför endast generella, verifierade storleksvinster i packningssökningen. Följ §46.2 och §94.

Vid packning av Extended får en separat startvariant skriva hela spegeln och literalområdet direkt före nollställning av återstående minne. Utelämna nollning endast för byte som bevisat skrivs före första läsning vid varje rendering. Bevara tecken och skala för samtliga råbyte, privata spegelplatser enligt §119, literalernas bitmönster och ordning, slumptillstånd, ram, projektminne, lokalt och delat tillstånd inklusive arrayer. Bevara distinkta startvärden, även negativa nollor. Skriv inte utanför respektive område. Bevisa storlekar, adresser och eventuell sammanhängande placering i alla aktuella COFF-layouter. Avstå vid osäkerhet, tomma räknarslingor eller risk för omslag.

Bygg alternativen strukturerat före frysning enligt §83. Bevara anropskontrakt, x87-miljö och återstart. Ändra inte VMOP, snabbexport, Float32, JIT, skript eller låtar. Inga antaganden om nodnamn eller låt. Testa syntetiska gränsfall, osäkra underlag, olika fyllningar, återanvänt minne och upprepad Win32-rendering. Verifiera vinnande ASM genom återbygge och helrendera enligt §94.

## 127. Kompakt sektions- och samplingsslinga för en röst

Utgå från §126:s vinnare och behåll den som jämförelse. I en separat packningskandidat för Extended enligt §116 får render_section och seq_render dela register, använda kompaktare spårstatus och förenkla adressberäkning, radhändelser och stereomix. Mät sektion, radhändelser och samplingsslinga separat och tillsammans. Jämför rå kod, initierade data, BSS, uppskattade bidrag och verklig Crinkler-packad spelare enligt §114. Redovisa även försök som förlorar. För in bara generella, verifierade vinster inom §46.2:s budget. Behåll annars en separat mätväg.

Bevara radgränser, sampleantal, spårordning, patch- och arrayadresser, separat tillstånd för delade patchar, initialvärden, projektminne och slumptalsordning. Tom rad, ny not, återanslag, OFF 255 och upprepad OFF ska ge samma not, gate, trigger och aktivitet som enligt §116. En trigger gäller bara första spelade samplet. Behåll inaktiva rösters tillstånd, effektsvansar och masterns styrvärden. Uteslut icke-ändliga värden per kanal före summering som tidigare. Bevisa bredd, gränser och registerinnehåll på varje väg inklusive hopp över inaktiva spår. Avstå vid osäkerhet.

Generera strukturerat före frysning enligt §83. Ändra inte VMOP, snabbexport, Float32, JIT, skript eller låtar. Inga låt- eller nodspecifika regler. Testa syntetiska fall med ett och flera spår, gränsfall, avvisade layouter, återstart och verklig Win32-rendering inklusive anropskontrakt. Återbygg vinnande ASM och helrendera enligt §94.

## 128. Direkt arraypekare och kortare avstånd för små arrayer

Utgå från §127:s vinnare och behåll den som bas. För Extended med bevisad stegad arraybas enligt §51.4 och kompakt spelare enligt §116–127, jämför ordindex med en direkt bytepekare samt deklarationsordning med korta arrayer först. Mät var för sig och tillsammans. Behåll logiska index i element. En direkt pekare ska räknas fram från rätt sektionsbas vid varje körning och flyttas exakt en hel grupp i byte per utfört anrop, även vid delade rutiner och fortsättningar. En fysisk permutation inom gruppen får inte ändra logiska identiteter, längder, typer, initieringsbitar, separat tillstånd eller läs- och skrivordning. Bevara skalärer, projektdata, normaliserade parametrar, VMOP, en rutin per definition och x87-stacken.

Behåll gränskontroller och bevis enligt §104 och §121 på alla vägar, även för kombinerade heltalsoperationer. Läsning utanför arrayen ger noll och skrivning ignoreras. Kontrollera områden, enheter, steg och adressbredder. Avstå vid osäkra underlag, oförenliga grupper, delat Global-minne eller risk för omslag. Generera strukturerat före frysning enligt §83. Inga nod- eller låtberoende genvägar. Ändra inte snabbexport, Float32, JIT, skript eller låtar.

Testa syntetiska träffar och avslag, flera instanser och sektioner, skilda startvärden, korta och långa avstånd, negativa index, övre gräns och upprepad Win32-rendering. Redovisa kod, initierade data, BSS, berörd skriptkod och verklig Crinkler-packad spelare enligt §114 inklusive negativa resultat. Inför bara verifierade generella vinster inom §46.2:s budget. Behåll en separat mätväg. Återbygg vinnande ASM och helrendera enligt §94.

## 129. Temporära värden i DSP-loopar

Utgå från §128:s packade vinnare och behåll den som jämförelse. Pröva att ta bort överflödiga skrivningar och återläsningar i skriptade loopar i Extended. Jämför heltalsregister, x87 och kombinationer på samma underlag. Använd strukturerade instruktioner före frysning enligt §83. Ingen ändring av VMOP, snabbexport, Float32, JIT, skript eller låtar. Inga regler beroende av nodnamn eller låt.

En borttagen skrivning ska bevisligen sakna synlig effekt för samtliga instanser och anrop. Bevisa privat lagring och att ingen läsning behöver det tidigare värdet, även vid återinträde, hopp, loopvarv och nästa sample. Bevara synliga utgångar, återkoppling, kvarstående tillstånd, gränskontroller, alias, baser, registerkontrakt, flaggor och heltalsomslag. Bevara operandordning, x87-stackens innehåll vid gränser och gränsen åtta register. Utökad mellanprecision tillåts enligt §94. Avstå vid osäkra underlag.

Testa syntetiska träffar och avslag med skilda instanser, alternativa ingångar, delade platser, levande register, stackdjup och upprepad Win32-rendering. Mät råkod, data, BSS, berörd skriptkod och verklig Crinkler-packad spelare enligt §114. Redovisa även negativa resultat. Behåll en separat mätväg och inför bara verifierade generella vinster inom §46.2:s budget. Återbygg vinnande ASM och helrendera enligt §94.

## 130. Delade jämförelser över förgreningar

Utgå från §129:s packade vinnare och behåll den som bas. I skriptad Extended-kod får flera alternativa grenar dela x87-laddningar eller samma jämförelse. Pröva även att behålla nyss beräknade värden på x87-stacken när laddningar därigenom försvinner. Mät alternativen separat och tillsammans. Använd strukturerade instruktioner före frysning enligt §83. Ingen ändring av VMOP, snabbexport, Float32, JIT, skript eller låtar. Inga nod- eller låtberoende regler.

Bevisa att varje berörd väg når exakt en av de ursprungliga jämförelserna, med samma operandordning, värdekällor och adresser. Inga extra läsningar över villkor, ändringar eller sidoeffekter. Bevara resultat för mindre, lika, större och oordnat vid samma precision, även noll med olika tecken. Bevara synliga skrivningar, återkoppling, kvarstående tillstånd, levande register och flaggor, stackbalans och x87-gränsen åtta register. Utökad mellanprecision tillåts enligt §94. Avstå vid alternativa ingångar, okända effekter, osäkra alias eller oklara livslängder.

Testa syntetiska träffar och avslag med skilda grenar, instanser, alternativa ingångar, register, flaggor, stackdjup och upprepad Win32-rendering. Redovisa råkod, data, BSS, berörd skriptkod och verklig Crinkler-packad spelare enligt §114 inklusive negativa resultat. Behåll en separat mätväg och inför bara verifierade generella vinster inom §46.2:s budget. Återbygg vinnande ASM och helrendera enligt §94.
