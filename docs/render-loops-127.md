# Kompakt sektions- och samplingsslinga för en röst

**Fluxerator-shared går från 3 096 till 3 070 byte.** Av tolv jämförda
varianter vann den som använder alla fem ändringarna. De två rutinerna
krymper tillsammans från 289 till 254 råbyte. Initierade data är
oförändrade. Mastern använder fyra extra byte i BSS.

## Vad som ändras

- `section` räknar sektionsadressen direkt i byte med
  `imul edi,eax,MONO_STRIDE*4` och `add edi,voice_data`. Den tidigare
  varianten räknar i dword och multiplicerar med fyra i `lea`. Vid
  små steg kan multiplikationens omedelbara operand bli bredare.
- `rows` använder teckenflaggan efter test av tom cell.
  Endast OFF har högsta biten satt bland tillåtna notkoder.
  Vid OFF flyttar `shl word [esi+1],8` föregående gate till trigger
  och sätter gate till noll. Nästa OFF ger därmed ingen ny puls.
  Aktivitet och not ligger utanför ordet. Spårräknaren jämförs i AL.
- `sample` låter ESI gå vidare till en extra post efter sista spåret,
  även när låten bara har ett spår. Den nollställs vid varje rendering
  och får gate ett efter radens sista cell. I `render_section` laddas
  gate, trigger och not på samma sätt för master och spår. Gate initierar
  aktivitet. Efter `movzx` är de tre höga byten i ECX noll. CL kan
  då läsa nästa fält och CH kan kvittera triggern. Samma räknargräns
  gäller som för `rows`. Mixen behåller sin exponentkontroll per kanal.
- `near` flyttar radfraktionen och spårposterna närmare ramen.
  Med speglade literaler ligger de efter projektminnet och före
  röstminnet. Utan speglade literaler ligger de direkt efter ramen.
  EBX pekar på `frame_input`. NASM väljer bredd på avstånden i samma
  BSS-sektion. Ett första försök med posterna efter hela röstminnet
  krävde breda avstånd och gav 3 103 byte för enbart denna ändring.
- `clear` använder `fldz` och `fstp qword` före VM-anropet.
  Bitmönstret för positiv nolla i binary64 nollställer båda
  angränsande binary32-utgångarna. Den tomma x87-stacken återställs
  omedelbart. Inga DSP-mellanresultat passerar minnet här.

Spelaren använder fortfarande [starten i §126](startup-126.md).
`combined` förenar `section`, `rows` och `sample`. Tillägget
`both` betyder både `near` och `clear`. Enbart `clear` ger tre
byte större EXE, men skillnaden mellan `combined-near` och
`combined-both` är tolv byte till den senares fördel.

## Mätning

Lokal Fluxerator-shared, 44 100 Hz, 14 spår, OFF 255.
Sektion och sequencer visar råbyte och uppskattade packade byte
för `render_section` respektive `seq_render`. Båda ingår i
`.text`. Objektstorlekar är utan värd. Alla objekt har 3 554
byte initierade data. EXE är hela den länkade filen med
`tools/play.asm`. Basens EXE är byteidentisk med §126.

| Variant | .text | BSS | Sektion | Sektion ≈ | Sequencer | Sequencer ≈ | EXE |
|---|---:|---:|---:|---:|---:|---:|---:|
| base | 2 033 | 14 338 596 | 56 | 44,19 | 233 | 191,78 | 3 096 |
| section | 2 032 | 14 338 596 | 55 | 42,54 | 233 | 193,48 | 3 095 |
| rows | 2 022 | 14 338 596 | 56 | 45,83 | 222 | 186,95 | 3 090 |
| sample | 2 018 | 14 338 600 | 75 | 60,15 | 199 | 171,96 | 3 092 |
| near | 2 028 | 14 338 596 | 56 | 44,69 | 228 | 188,90 | 3 092 |
| clear | 2 030 | 14 338 596 | 53 | 44,24 | 233 | 190,50 | 3 099 |
| rows-sample | 2 007 | 14 338 600 | 75 | 60,68 | 188 | 162,00 | 3 080 |
| section-rows | 2 021 | 14 338 596 | 55 | 43,35 | 222 | 185,22 | 3 093 |
| combined | 2 006 | 14 338 600 | 74 | 57,26 | 188 | 163,66 | 3 075 |
| combined-near | 2 001 | 14 338 600 | 74 | 57,40 | 183 | 159,73 | 3 082 |
| combined-clear | 2 003 | 14 338 600 | 71 | 55,29 | 188 | 162,79 | 3 073 |
| **combined-both** | **1 998** | **14 338 600** | **71** | **56,02** | **183** | **157,97** | **3 070** |

## Gränser och sökning

Bara den samlade vinnaren läggs till i ordinarie Extended-packning
inom §46.2:s jämförelsebudget. Vid full budget kan en senare kandidat
utgå. §126:s variant behålls. Utöver §116:s krav gäller högst 255 spår,
notbyte 0–120 eller 255 och plats för ytterligare en dword inom
gränsen för extra BSS. Den separata mätningen kräver att hela
jämförelsen kan göras på samma underlag. Snabbexport och Float32
använder sina tidigare vägar.

## Upprepa försöket

Kör från projektroten i PowerShell 7 med en ny katalog och en betrodd
lokal låt. Ange sökvägen till Crinkler i `SYNTHEN_TEST_CRINKLER`.

```powershell
$env:SYNTHEN_BENCH_SONG = 'Fluxerator/Fluxerator-shared.json'
$env:SYNTHEN_BENCH_OUTPUT = 'target/render-loops'
cargo test --locked --release --bin synthen measure_render_loops -- --ignored
if ($LASTEXITCODE) { throw 'ASM generation failed' }
foreach ($file in Get-ChildItem -LiteralPath $env:SYNTHEN_BENCH_OUTPUT -Filter *.asm) {
    ./tools/build-song.ps1 -Asm $file.FullName -Crinkler $env:SYNTHEN_TEST_CRINKLER
}
Get-ChildItem -LiteralPath $env:SYNTHEN_BENCH_OUTPUT -Filter *.exe | Select-Object Name,Length
```

NASM 3.02, Crinkler 3.0b, Windows SDK 10.0.26100.0 um/x86,
`/COMPMODE:FAST /HASHTRIES:1 /HASHSIZE:64 /ORDERTRIES:1000`.
Använd `nasm -Werror -f win32` separat för råstorlekar och
`/REPORT:fil.html` vid länkning. Beräkna varje rutins bidrag med
[rapportläsaren](../tools/crinkler_report.py) som
`units(start, slut) / (8 * precision)` från symbolen till byten
efter första `ret` med exklusivt slut. Förändrad omgivande kod kan
påverka uppskattningen även för en oförändrad rutin.

De syntetiska testerna kräver ingen låtfil. På Windows kör
`cargo test --release --test mono_render -- --include-ignored`
för att även kontrollera alla alternativen med NASM och Win32.

## Verifiering

Kontroll efter de sista gränskontrollerna gav identisk ASM för alla
tolv varianter. De syntetiska Win32-proven jämför dem med basen vid
bland annat återanslag, två OFF i följd, slumptal, delat projektminne,
separata arrayer och icke-ändliga värden per kanal. De omfattar ett,
två och 255 spår. Vid 256 spår finns §126:s variant kvar i sökningen.

Vinnaren länkades separat med `tests/support/render.asm`,
`/SUBSYSTEM:CONSOLE /ENTRY:test_start` och samma packningsflaggor.
Två helrenderingar i samma process klarade anropskontrakt, gränser och
återstart. Alla 5 968 421 stereosampel var ändliga och signalen skild
från tystnad. PCM-strömmen matchade §126 med SHA-256
`0e2c73b068a8a4d58fb5ff31d6e8af7305388a030ed64f63d40b450f3795386d`.

Ordinarie packning med `--size-budget 24 --optimize-calls --outline`
gav 174 byggen och två renderingar. Bygge 155 var basen på 3 096
byte och bygge 156 var vinnaren på 3 070 byte,
`vm-math-legacy-mono-render-dec-inline-ret+data-FAST-64-1000`.
Den extra jämförelsen tog platsen för den sista
`vm-math-absolute-legacy-11` som kostade 3 434 byte i §126.
Sökningen garanterar inget globalt minimum.

Vinnarens ASM matchade `combined-both` byte för byte. Separat
återbygge med NASM och Crinkler gav samma EXE med SHA-256
`d678d7d7a3457462711077c4823c8b186af448ce03f8599400f3c27f692a7afc`.
