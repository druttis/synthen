# Fas 44 – Delade DSP-rutiner med implicit arbetsbas och loopar

Den separata [generatorn](../examples/dsp44/main.rs) bearbetar Synthens Win32-ASM efter val av opkodnummer. Den återanvänder rutinerna från den befintliga exportören och ändrar hur de anropas och adresserar minnet. Avgränsningen gör att samma patchdata, x87-operationer och sequencer kan jämföras med [fas 43](crinkler-43.md). Ordinarie export och snabbexport är oförändrade.

## 44.1 – Implicit arbetsbas

[Basbindningen](../src/packing/dsp/base.rs) söker i genererade kernel-rutiner efter upprepade åtkomster med samma första argument. Tidigare sparade varje åtkomst EAX, läste en förskjutning från stacken, använde den ihop med EDI eller EDX och återställde EAX. Nu sparas EBP vid rutinens ingång. MOV och LEA bildar en arbetsadress utan att ändra flaggorna. Efterföljande operationer når minnet relativt EBP. Minst tre åtkomster krävs och hela rutinen måste kännas igen.

Argumenten flyttas fyra byte på stacken av det extra sparade registret. Vid sekundära uppslag räknas även tillfälligt sparade register in. Arraytabellens ursprungliga EBP läses från stacken när den behövs. Samma RET frigör samma argument efter återställning av EBP. Okända instruktioner, olika basregister, anrop och hopp utanför rutinen hindrar ändringen. Kodanalysen förutsätter Synthens genererade instruktioner och makron.

Fluxerator har 72 sådana statiska åtkomster i sju rutiner. Den oberoende granskningen återskapade varje ursprunglig åtkomst. Den opackade koden blev 420 byte mindre. Ensam ökade ändringen ändå EXE-filen med fyra byte.

## 44.2 – Stegvisa parametrar

[Loopgeneratorn](../src/packing/dsp/loops.rs) känner igen minst fyra efterföljande anrop med två heltalsladdningar, tre argument och samma mottagare med RET 12. Tillståndets position och den andra förskjutningen måste följa var sitt konstant steg. Literalerna måste ligga intill varandra utan utfyllnad. Värdena beräknas aldrig om. Båda användningarna läser samma ursprungliga bitmönster. Räknaren ligger på CPU-stacken. ECX och aritmetikflaggorna återställs inför varje anrop och sista anropets utgående värden bevaras.

I Fluxerator kunde två följder om sju anrop vardera ersättas. Arbetspositionen ökar med 16 byte och övrigt steg är 9 respektive 1. Första anropet i respektive serie får sina indata på annat sätt och ligger kvar. En annan serie med oregelbundna steg lämnas också kvar. Inga av dessa låtspecifika tal behövs av generatorn.

## 44.3 – Mätning

Basen är Fluxerator-43.asm från ordinarie import av Fluxerator.json. Den ombyggda basens EXE är byteidentisk med föregående vinnare. Samma verktyg och flaggor som i fas 43 användes, NASM 3.02, Crinkler 3.0b, /COMPMODE:INSTANT /HASHTRIES:1 /HASHSIZE:4 och Windows SDK 10.0.26100.0. Kod och data före packning avser Crinklers länkningslogg. Packade delkostnader kommer från /REPORT och utesluter viss fast overhead. Valet görs på hela EXE-filen.

| Fluxerator | Kod, B | Data, B | Packad kod, B | Packade data, B | EXE, B | Rendering, s |
|---|---:|---:|---:|---:|---:|---:|
| base | 11 308 | 4 856 | 3 977,15 | 2 148,85 | 6 473 | 151,924 |
| bound | 10 888 | 4 856 | 3 980,55 | 2 148,85 | 6 477 | 157,875 |
| looped | 11 176 | 4 856 | 3 954,23 | 2 148,85 | 6 451 | 150,937 |
| combined | 10 756 | 4 856 | 3 935,62 | 2 148,85 | 6 432 | 160,687 |

Beacon-43.asm innehåller inga matchande rutiner. Alla tre försök ger samma ASM som basen. Generatorn tar bort dubletter före bygge. Basen har 1 584 byte kod och 1 442 byte data före packning, 1 892 byte EXE och 2,257 s rendering. Beacon verifierar reservvägen. Endast Fluxerator mäter förbättring på en hel låt med dessa kodformer.

Tiden avser ett anrop med QueryPerformanceCounter enligt [mätmetoden i fas 43](crinkler-43.md), med -DSINGLE_RENDER -DTIME_RENDER i tests/support/render.asm. Körningarna överlappade andra renderingar. Vinnaren tog 8,8 s längre än basen i detta prov. För att avgöra om skillnaden är bestående behövs upprepade isolerade mätningar. Optimeringen valdes efter storlek och ljud.

Samtliga fyra Fluxerator-byggen och Beacon matchade fas 43 över hela stereo-PCM, 47 747 368 respektive 23 040 000 byte. Vinnaren och Beacon dubbelrenderades dessutom med ABI-, gräns- och upprepningskontroll. Ljudet avser ASM i Win32-testvärden. Ingen manuell WinMM-uppspelning gjordes.

Vinnaren combined sparar 41 byte (0,63 %). Till 4 096 återstår 2 336 byte och till originalets historiska 2 603 återstår 3 829 byte. SHA256 för EXE är 713404C82DAC99408710BCB2E074FCAF635929B2305B4C14EC0B7C49A20F4EC8.

## Reproduktion

Kör från projektroten med PowerShell 7, NASM, Windows SDK x86, Rust och Crinkler. Sätt $crinkler till sökvägen för Crinkler.exe. Välj nya kataloger under target och betrodd lokal ASM eftersom testvärden kör den genererade maskinkoden. Enhetstesterna behöver inga lokala låtar eller externa packverktyg.

~~~powershell
cargo test --release --example dsp44
./tools/compare-crinkler43.ps1 -Dsp44 -Asm Fluxerator/Fluxerator-43.asm -Directory target/flux44 -Crinkler $crinkler
./tools/compare-crinkler43.ps1 -Dsp44 -Asm Beacon/Beacon-43.asm -Directory target/beacon44 -Crinkler $crinkler
~~~

Skriptet dubbelrenderar varje unik variant med ABI- och gränskontroller och jämför PCM mot basen. Enbart en strikt mindre fil med identisk PCM kan vinna. Tiden i skriptet inkluderar bygge av testvärden och båda renderingarna. Den kan därför inte direkt jämföras med tabellens tider. Utan -Dsp44 kör skriptet fortfarande försöken i fas 43.
