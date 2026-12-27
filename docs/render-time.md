# Genereringstid i Win32-spelaren

`render_time` är ett separat mätverktyg för Windows. Det sparar en ASM och en EXE med lägst uppmätt mediantid bland verifierade varianter. Den vanliga storleksoptimeringen i F6 och CLI fortsätter att välja minsta verifierade EXE. Snabb ASM kräver fortfarande inga externa program.

## Kör en mätserie

Använd en ny export från Synthen som du själv litar på. Verktyget assemblerar källan och kör den som maskinkod på datorn. Du behöver Rust, NASM i PATH, Windows SDK med x86-bibliotek och Crinkler. Ange ett nytt utfilnamn med ändelsen `.exe` och lämna även motsvarande `.asm` ledigt.

```powershell
$crinkler = 'C:\tools\crinkler30b\Win64\Crinkler.exe'
cargo build --release --locked --bin synthen
./target/release/synthen.exe --export-asm demos/songs/song.json target/reference.asm
cargo run --release --locked --example render_time -- target/reference.asm target/measured.exe $crinkler
```

Kör bara en mätserie åt gången. En lång låt med många varianter kan ta tiotals minuter. Vid varje ändring i låt, precision eller export måste mätningen göras om. Bygg om den sparade ASM-filen med `./tools/build-song.ps1 -Asm target/measured.asm -Crinkler $crinkler`.

## Kombinera storlek och hastighet

Spara den storleksoptimerade ASM-filen från F6 som `target/small.asm`. Använd den direkt som referens för tidsmätningen.

```powershell
cargo run --release --locked --example render_time -- target/small.asm target/balanced.exe $crinkler
```

Mätverktyget behåller spelarens värd och känner igen en inlinad sequencer. Det provar 24 bitars signifikand bara när avrundningskoden visar att exporten använder f32. Vid okänd precision utgår det från befintligt kontrollord. Den snabbaste verifierade varianten kan vara större än storleksvinnaren.

## Så läses resultatet

En separat profilkörning markerar skrivningar som ger subnormala f32-värden. Radnumren avser originalets ASM. De visar vilka skrivningar som träffades med skydd aktivt, eftersom ett tidigt skydd kan hindra ett senare värde från att bli subnormalt. Vid profileringsfel återstår referensen och försök som inte behöver profilen.

| Namn | Försök |
|---|---|
| reference | Ursprunglig ASM och precision |
| full | Skydda identifierade flyttalsskrivningar till röstminne, arrayer, projektminne och återkopplade lanes |
| selective | Skydda bara de skrivningar som träffade i profilkörningen |
| selective-arithmetic | Kombinera profilens skydd med aritmetik utan extra release- eller cachekod |
| inactive | Hoppa över subtraktion och klampning när en lokal release har nått exakt +0 och steget är positivt |
| cache | Återanvänd ett rent exp2-uttryck när samtliga variabla operander har samma bitmönster |
| arithmetic | Ersätt matchande x87-indexoperationer med heltalskod och pröva 24 bitars signifikand för f32 |
| combined | Kombinera inaktiv release, återanvändning och aritmetik med brett skydd |
| combined-selective | Kombinera samma försök med profilens skydd på den ursprungliga koden |

Kandidater med identisk källkod mäts bara en gång. Matchningarna är avsiktligt snäva. Ett tyst spår kan fortfarande styra ett annat instrument. Ett OFF avbryter därför varken oscillatorfas, slumptal, modulation eller effektsvansar. Varje exp2-cache använder 12 byte plus 4 byte per variabel operand, delat mellan röster. Träff kräver samma operander även när rösten byts. En cachemiss räknar om värdet. x87 med 24 bitars signifikand har större exponentområde än f32. Varken precisionsbytet eller nollning av subnormaler är säkert för alla låtar.

Varje kandidat körs i en egen process per mätning. QueryPerformanceCounter mäter första anropet till `_synthen_render` inklusive initialisering. Första omgången kontrollerar även en extra rendering i samma process med en annan fyllning i utbufferten. Den ingår inte i tiden. Andra omgången kör varianterna i omvänd ordning. Tredje omgången följer första ordningen. Verktyget kontrollerar ABI, buffertgränser, antal stereoramar och varje PCM-byte, inklusive tecknet på noll. En enda avvikelse underkänner försöket. Ändras referensen avbryts serien.

Median, min–max och nanosekunder per stereoram gäller enbart renderingen. Assemblering, packning, filskrivning, uppackning och uppspelning ingår inte. EXE-storleken avser det ordinarie uppspelningsprogrammet. Vid lika median behålls första kandidaten, med referensen först. Upprepa mätningen om spridningen är stor jämfört med vinsten.


## Mätning 27 december 2026

Windows x64, Intel Core i5-14400F, logiska processorer 0–11. Referensexport från master 3df87c6 med f32, mätverktyg från arbetet i §22. NASM 3.02, Windows SDK 10.0.26100.0 x86, Crinkler 3.0b med `/COMPMODE:INSTANT /HASHTRIES:1 /HASHSIZE:4`. Lokala källor till Fluxerator ingår inte i repot. song3.json saknades vid mätningen.

| Indata | Hz | Stereoramar | Subnormala skrivställen |
|---|---:|---:|---:|
| song.json | 48 000 | 737 280 | 0 av 35 |
| Glass-Harbor.json | 48 000 | 1 404 878 | 0 av 79 |
| Fluxerator | 44 100 | 5 968 421 | 138 av 1 057 |

Grundserien på demolåtarna kördes före rättningen som ignorerar skillnader i radslut. Där gav `selective` samma maskinkod som referensen och extramätningen är utelämnad. Fluxerator kördes med den gemensamma profileringsrutinen för att hålla koddelen under Crinklers gräns på 64 KiB. 17 av de 138 träffade skrivställena skrev till arrayer.

### song.json

| Variant | Median s | Min–max s | Tid mot referens | ns/ram | Cache B | EXE B | Δ byte |
|---|---:|---:|---:|---:|---:|---:|---:|
| reference | 0,680 | 0,673–0,689 | +0,00% | 921,7 | 0 | 2209 | +0 |
| full | 0,689 | 0,682–0,698 | +1,33% | 934,0 | 0 | 2348 | +139 |
| cache | 0,651 | 0,645–0,658 | -4,18% | 883,2 | 32 | 2265 | +56 |
| arithmetic | 0,681 | 0,667–0,690 | +0,27% | 924,2 | 0 | 2219 | +10 |
| combined | 0,645 | 0,644–0,652 | -5,05% | 875,2 | 32 | 2413 | +204 |
| combined-selective | 0,639 | 0,601–0,640 | -5,96% | 866,8 | 32 | 2277 | +68 |

### Glass-Harbor.json

| Variant | Median s | Min–max s | Tid mot referens | ns/ram | Cache B | EXE B | Δ byte |
|---|---:|---:|---:|---:|---:|---:|---:|
| reference | 1,501 | 1,466–1,534 | +0,00% | 1068,3 | 0 | 3665 | +0 |
| full | 1,516 | 1,482–1,548 | +1,01% | 1079,1 | 0 | 3896 | +231 |
| cache | 1,454 | 1,416–1,467 | -3,12% | 1034,9 | 48 | 3760 | +95 |
| arithmetic | 1,488 | 1,475–1,495 | -0,86% | 1059,1 | 0 | 3691 | +26 |
| combined | 1,483 | 1,362–1,487 | -1,19% | 1055,6 | 48 | 4020 | +355 |
| combined-selective | 1,479 | 1,383–1,479 | -1,46% | 1052,7 | 48 | 3794 | +129 |

### Fluxerator

| Variant | Median s | Min–max s | Tid mot referens | ns/ram | Cache B | EXE B | Δ byte |
|---|---:|---:|---:|---:|---:|---:|---:|
| reference | 83,934 | 81,428–84,404 | +0,00% | 14062,9 | 0 | 9352 | +0 |
| full | 31,309 | 30,652–32,885 | -62,70% | 5245,8 | 0 | 11496 | +2144 |
| selective | 29,844 | 29,673–32,568 | -64,44% | 5000,3 | 0 | 10005 | +653 |
| inactive | 81,694 | 78,360–82,176 | -2,67% | 13687,6 | 0 | 9412 | +60 |
| cache | 81,120 | 78,752–85,083 | -3,35% | 13591,5 | 396 | 9891 | +539 |
| arithmetic | 53,280 | 51,391–54,762 | -36,52% | 8927,0 | 0 | 9466 | +114 |
| combined | 20,087 | 19,964–20,980 | -76,07% | 3365,6 | 396 | 12383 | +3031 |
| combined-selective | 19,268 | 19,005–19,904 | -77,04% | 3228,3 | 396 | 10771 | +1419 |

Fluxerator nådde målet under 23 sekunder med 19,268 sekunder i median, 4,36 gånger snabbare än referensen. Den snabbaste varianten kostade 1 419 extra byte. Alla tre vinnarna byggdes om med tools/build-song.ps1 och gav identisk SHA-256 för respektive EXE. De mindre skillnaderna för demolåtarna bör tolkas mot spridningen i tabellerna.
