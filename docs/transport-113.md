# Transport och styrspår i Win32

## Användning

Högerklicka på ett tomt spårs rubrik och välj **Change to Value Track**.
Skriv exempelvis 064 för en halv nivå. 000 öppnar gate med värdet noll.
OFF nollställer värdet och stänger gate. En tom rad håller läget.

Öppna styrpatchen, lägg till **Track Output**, ge den ett namn och anslut
utgången från Value. Lägg till **Track Input** i instrumentet eller FX.
Välj spår och signal i noddialogen. Koppla utgången som vilken annan signal
som helst. En annan styrpatch kan också ta emot signalen. Uppspelningen
sorterar spåren efter beroenden. Cykler avvisas.

## Export

Låtkonstanterna viks i DSP före gemensam specialisering. Transporten använder
originalsekvensen och spelarens heltalsräknare för rader och sample.
Enbart lästa positioner och deras beroenden genereras. Pattern-ID:n hämtas ur
originalsekvensen även när packaren delar patterns i mindre block.

Styrspåren ligger först i sekvensen och delar patternpool med notspåren.
Deras beständiga processorer körs även före första värdet och efter OFF.
Styrvärdet använder samma ord som velocity. Publicerade signaler får egna
ord efter deklarerat projektminne och komprimeras vid export. Länkningen
följer läsare genom flera styrpatchar. Slumpanrop och synliga skrivningar
till projektminne kan hålla en styrpatch vid liv även utan mottagare.

## Mätning

Snabbexport med NASM win32 och samma tools/play.asm, Crinkler 3.0b FAST,
HASHTRIES 1, HASHSIZE 64 och ORDERTRIES 1000. Kod och data är sektionerna
.text och .data i syntobjektet. EXE inkluderar uppspelningskod.
BSS räknas inte som lagrade byte.

| Underlag | Kod | Data | EXE | Stereoramar |
|---|---:|---:|---:|---:|
| Startlåten | 999 | 75 | 1 341 | 368 640 |
| Fluxerator-shared 44,1 kHz | 2 561 | 3 796 | 3 677 | 5 968 421 |
| Två styrsignaler, radfas och låtprogress | 770 | 88 | 1 135 | 737 280 |

Både startlåten och Fluxerator-shared gav byteidentisk snabbexport före och
efter specialiseringen jämfört med dfb1a39. Fluxerator är lokalt material.
Mätningen använde en separat kopia med OFF ändrat från 121 till 255.
Alla tre programmen helrenderades med tools/render-pcm.ps1 och kontrollerades
för längd, ändliga värden och signal skild från noll.

Styrprovet kan återskapas genom att sätta SYNTHEN_CONTROL_FIXTURE till en
ledig JSON-sökväg och köra cargo test --bin synthen value_project_survives.
Exportera sedan filen med --export-asm eller --pack-exe. De separata
integrationstesterna transport och value_export kan köras med --include-ignored
på Windows med NASM och Windows SDK.

Med --pack-exe --outline --optimize-calls och storleksbudget 24 blev
Fluxerator-shared **3 532 byte** efter 172 byggen och två helrenderingar.
Den sökningen kördes före den sista rättningen av olästa ingångar och
polyfont minne. Slutbygget producerade identisk snabbexport för alla tre
underlag. Styrprovet packades med slutbygget och budget 0 till **1 113 byte**
efter 64 byggen och två helrenderingar. Sökningarna är inte uttömmande.
