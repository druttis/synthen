# En FX-graf för hela låten

## Den gemensamma grafen i §38

Editor och exportör använder nu en gemensam FX-patch. Varje spår väljer en namngiven ingång efter röstsummeringen. För extra ingångar lagrar exportören destinationens ordposition och en flagga för mono. Med enbart standardingången behövs ingen sådan kod. Last FX läser automatiskt den gemensamma utgångens föregående stereosample. Äldre låtar med extra FX-lanes avvisas vid öppning. Lanes finns kvar internt för jämförelse och befintliga tester.

Ny mätning på basen ee9f094 med implementationen i samma ändring som denna tabell. Samma CPU, verktyg och metod som under Reproduktion. Alla elva Win32-varianterna i det utökade provet matchade respektive beräknat impulssvar i båda kanalerna.

| Fall | Routing | EXE byte | Median ms | Min–max ms | ns/stereoram |
|---|---|---:|---:|---:|---:|
| Serie | Lanes | 1162 | 13,000 | 12,444–14,130 | 67,71 |
| Serie | Gemensam | 1128 | 10,819 | 9,883–11,445 | 56,35 |
| Parallell | Lanes | 1190 | 13,501 | 12,628–14,161 | 70,32 |
| Parallell | Gemensam | 1184 | 10,676 | 10,515–13,727 | 55,60 |
| Återkoppling | Lanes | 1279 | 13,559 | 13,063–15,165 | 70,62 |
| Återkoppling | Gemensam | 1181 | 10,546 | 9,763–11,150 | 54,93 |

Skillnaden är 34, 6 respektive 98 byte. Den tidigare prototypen hade en fast fördelning av spår på två ingångar. I parallellprovet kostar den generella lösningen 21 byte mer än prototypen. Återkopplingsprovet använder lokalt minne för den enskilda effektens föregående värde. Det mäter inte kostnaden för Last FX på hela grafen. Separata funktionstester finns i [shared_fx.rs](../tests/shared_fx.rs).

## Ursprunglig förstudie

Förstudie enligt SPEC.md §36.3 på deab5a0 med provkoden i [fx_study.rs](../tests/fx_study.rs). Ingen ändring av låtformat, editor eller ordinarie export.

## Resultat

Med en enda FX-graf minskade spelaren med 34 byte i seriekedjan, 27 byte med parallella ingångar och 116 byte med återkoppling och färdig spårmix. Alla åtta Win32-spelarna gav samma bitar som respektive beräknat impulssvar i båda kanalerna genom alla 192 000 stereoramar.

| Fall | Routing | EXE byte | Median ms | Min–max ms | ns/stereoram |
|---|---|---:|---:|---:|---:|
| Serie | Lanes | 1162 | 14,892 | 14,373–24,373 | 77,56 |
| Serie | Gemensam Master | 1128 | 11,531 | 10,186–25,196 | 60,06 |
| Parallell | Lanes | 1190 | 13,190 | 12,652–15,509 | 68,70 |
| Parallell | Per röst | 1163 | 12,323 | 11,067–14,201 | 64,18 |
| Parallell | Färdig spårmix | 1163 | 12,374 | 10,798–14,345 | 64,45 |
| Återkoppling | Lanes | 1279 | 14,068 | 13,505–18,953 | 73,27 |
| Återkoppling | Per röst | 1165 | 10,268 | 9,831–11,474 | 53,48 |
| Återkoppling | Färdig spårmix | 1163 | 10,351 | 10,167–12,914 | 53,91 |

Medianen sjönk i varje par. Intervallen överlappar för serie och parallell. Skillnaden mellan skrivning per röst och per spår är för liten för en hastighetsrekommendation. Storlekarna gäller dessa små spelare med fast strategi. Full sökning i exportdialogen kan ge andra vinnare.

## Vad jämförelsen mäter

Fyra spår spelar varsin samtidig impuls med velocity 32, 64, 16 och 48 följd av tystnad. Tredje spåret är mono som dupliceras. Övriga har halva nivån till höger. Varje låt är fyra sekunder vid 48 kHz. Rust-referensen kontrolleras för lanes och graf byggd med ordinarie DSP. Spårmixprovet gör sin ändring först i genererad ASM. Alla Win32-prov kontrolleras mot en separat beräkning.

- **Serie.** Två effekter följda av Master. Dämpning, kanalbyte och ytterligare dämpning utförs i en enda DSP-nod i den gemensamma versionen. Ingen extra ingång behövs. Resultatet inkluderar vinsten av att slå ihop uttryck.
- **Parallell.** Spår 1 och 2 summeras till Room i mono. Spår 3 och 4 summeras till Wide i stereo. Room skickas lika till vänster och höger, Wide byter kanal och dämpar den ena. Master dämpar summan.
- **Återkoppling.** Room adderar halva föregående utgång. Lanes använder Last FX från egen lane. Grafen sparar ett lokalt värde. En del av vinsten kommer av att generella historiktabeller försvinner. Det säger inte vad en graf med många historikläsare kostar.

Provet per röst använder tre namngivna `accum` och lämnar kvar spelarens ordinarie spårsändning med nollsignal. Provet per spår specialiserar `seq_send` efter spårindex i testets Win32-kod. Wide använder befintlig stereoingång. Room får ett extra ord som nollställs med ingångarna. Efter spårsummering och Last Track avrundas först summan av vänster och höger, sedan multiplikationen med 0,5 och till sist ackumuleringen. Kanalbredderna är kända för testet. En allmän portväljare ingår inte.

## Rekommendation och kompatibilitet

Gå vidare med en graf och bind varje spår till en namngiven ingång med stabilt ID och mono- eller stereobredd. Låt bindningen tillhöra spåret så att samma instrument kan skickas till olika ingångar. Summera efter färdig spårmix i spårordning. Då finns Last Track, polyfoni och filtrering av icke-ändliga värden kvar före konverteringen. Generera bara de konverteringar och temporära värden som behövs. En enkel stereokedja kan använda vanlig Master direkt.

Följande behöver beslutas före ett formatbyte.

- De exakta binära nivåerna här gör att nedmix före och efter summering ger samma svar. Andra Float32-värden kan avrundas olika. För identiskt äldre ljud kan en stereosumma behöva bevaras fram till nedmixen.
- Last FX begränsar historiken till intervallet −1 till 1. Testsignalen ligger inom intervallet. Rå återkoppling i en cykel fördröjer i dag sändningen från högsta lane-index utan den begränsningen. En framtida graf behöver hålla dessa två beteenden isär och ange fördröjningspunkten uttryckligt.
- Varje förekomst av en återanvänd effekt behöver eget minne. En tom lane som vidarebefordrar ljud får inte försvinna om Last FX läser dess utgång. Ordning för projektminne och slumpanrop måste bevaras där den påverkar ljudet.
- Prova överlappande röster, flera olika spårbindningar till samma instrument, långa delay- och reverbsvar samt verkliga låtar före beslut om att ersätta lanes. Den här mätningen omfattar varken användargränssnitt, migrering eller JIT-prestanda.

## Reproduktion

Intel Core i5-14400F, logisk processor 2. NASM 3.02, rust-lld, Windows SDK 10.0.26100.0 x86, Crinkler 3.0b med `/COMPMODE:INSTANT /HASHTRIES:1 /HASHSIZE:4`. Specialized, strikt Float32, ordinarie opkodordning. QPC mäter endast renderingen. Tre omgångar med roterande startordning, två uppvärmningar och sju mätningar per process ger 21 mätningar per variant. Packningen använder separat spelare utan tidmätning.

Ange sökvägen till Crinkler i `SYNTHEN_TEST_CRINKLER`. Kör följande i en separat PowerShell-process på en dator med minst tre tillgängliga logiska processorer.

```powershell
$process = Get-Process -Id $PID
$process.ProcessorAffinity = 4
cargo test --release --offline --test fx_study -- --include-ignored --nocapture --test-threads=1
```
