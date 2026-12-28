# Storleksoptimering av Win32-exporten

Kör från projektroten i PowerShell 7. Använd bara betrodda låtar och assemblerfiler. Mätningen bygger och kör x86-kod lokalt.

~~~powershell
cargo build --release --locked
./tools/pack-song.ps1 -Song song.json -Output target/song.exe -Crinkler $crinkler -SizeBudget 12
./target/release/synthen.exe --size-variants target/song.asm target/alternativ
~~~

Ange sökvägen till Crinkler i $crinkler. Välj en ny katalog för alternativen. Rust genererar en deterministisk lista. Budgeten begränsar hur många extra varianter som renderas och packas efter det vanliga urvalet. Noll är standard. En liten budget prioriterar kortare värd, låtspecifik sequencer och direktkod. Högre budget tar även med alternativa kodningar av pattern. Varje kandidat ska ge identisk x87-PCM och en strikt mindre EXE för att ta över. För återbygge med tools/build-song.ps1 måste kommentaren som väljer värd finnas kvar. Se [spelarens villkor och uppspelningstest](player.md).

## Separata experiment

Python 3.11 eller senare används enbart för att upprepa de fristående experimenten. Installera Capstone 5 för analysen. Mätningen behöver NASM, Windows SDK med x86-bibliotek, rust-lld och Crinkler. Verktyget sparar sökparametrar, kontrollsummor, mätvärden och vinnande filer. Använd en ny utmatningskatalog. Sökningen testar först oberoende varianter och korsar sedan de fyra bästa med nya ändringar. Budgeten här räknar bara kombinationer. Denna sökning använder direktlänkning med FAST och skiljer sig från INSTANT i pack-song.ps1.

~~~powershell
python -B -m unittest discover -s tools/size20
./target/release/synthen.exe --export-asm song.json target/song.asm
python tools/size20/search.py target/song.asm target/search --crinkler $crinkler --host --budget 24 --runs 1 --seed 20
python tools/size20/analyze.py target/search/baseline/song.obj
~~~

## Resultat

En ny Rust-export av song.json gav **1966 byte** med direktkod, registeråteranvändning, kort värd, låtspecifik sequencer och sorterade konstanter. Det sparar 132 byte jämfört med 2098. Tabellen nedan gäller den ursprungliga sökningen på äldre ASM.

Se [alla mätningar](results.md). Referenserna var den lokala exporten av song.json (specialized, 48 kHz, 737 280 stereoramar), Glass-Harbor (compact-frequency, 1 404 878 ramar) och ett lokalt vokalutdrag med sex patterns (576 000 ramar). Budgetarna var 24, 12 och 8. NASM-koden innehåller precision och slumpstart. För varje alternativ jämfördes hela renderingen som 32-bitars stereosampel med samma referens. Lokala indata och binärfiler ingår inte i Git. Senare utökningar av vilka instruktioner sökverktyget känner igen kan ändra kandidatlistan.

| Låt | Referens | Minst | Sparat | Ändringar |
|---|---:|---:|---:|---|
| song | 2098 | 1977 | 121 | Direktkod, register, kort värd, sorterade konstanter |
| Glass-Harbor | 3384 | 3317 | 67 | Kort värd, dispatch, sequencer |
| Vokalutdrag | 12952 | 12844 | 108 | Kort värd, sequencer |

Kortare värdkod sparade 45–56 byte ensam. På song sparade direktkod med registeråteranvändning 59 byte ensam. På Glass-Harbor kostade samma grepp 65 byte. Sequencern sparade 11–47 byte. På song gav andra matematiksekvenser en byte och x87-stackändringen ensam noll. Att dela fyra identiska byte med andra tabeller kostade 19 byte på både Glass-Harbor och vokalutdraget. Song saknade en träff. Tidigare bytepoolförsök gav 2122 eller 2136 byte för song och 3417 eller 3456 för Glass-Harbor. Ingen av de fem nya patternkodningarna vann här. Extra avkodning kan äta upp hela datavinsten.

## Fördelning i song

NASM-listning och COFF före Crinkler. Registerkolumnen räknar minnesoperander med bas eller index. Övriga adresskolumner anger byte inom den lagrade koden för displacement med respektive utan register. Direkta immediater och tabellvärden ingår i lagrat. Adresskolumnerna ska inte adderas till totalen.

| Del | Lagrat | Register | Offset | Absolut |
|---|---:|---:|---:|---:|
| Routing |16|0|0|0|
| Pattern och sekvenser |160|0|0|0|
| Patchar |192|0|0|0|
| Konstanter |128|0|0|0|
| Arbetsdata |16|0|0|0|
| Värddata |52|0|0|0|
| Renderingsrutin |124|7|20|20|
| Matematiska konstanter |14|0|0|0|
| Matematik |95|8|4|4|
| Hopptabell |40|0|0|0|
| Dispatch |46|5|4|4|
| DSP |1843|427|207|68|
| Sequencer |457|32|64|60|
| WinMM |208|0|0|36|

Totalt 3391 byte plus 6 282 980 byte reserverad BSS. 42 konstantreferenser använder EBX. Crinkler uppskattar kod till 1334,59 byte, data till 274,12, importkod till 121,16, importdata till 15,66 och fortsättningshopp till 4,56. Återstående cirka 313 byte inkluderar bland annat uppackning och PE-struktur. PE-signaturen börjar vid offset 4 och SizeOfHeaders är 64. Delar överlappar och komprimeringen beror på omgivande kod. Den färdiga filen är exakt 2098 byte.
