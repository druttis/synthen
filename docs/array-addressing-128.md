# Direkt arraypekare och kortare avstånd för små arrayer

**Fluxerator-shared går från 3 070 till 3 067 byte.** Tre kombinationer
delar förstaplatsen. Av dessa har `combined-integer` minst råkod.
Den använder en direkt pekare, korta arrayer först och heltalsskrivningar
för att nollställa stereoutgången. Data och BSS är oförändrade.

## Var vinsten uppstår

Med exakt samma renderingsslinga som [§127](render-loops-127.md)
blir samtliga tre ändringar större efter packning. Kombinationen
sparar 17 råbyte i `.text` men EXE växer med fem byte. När även
nollställningen byts från `fldz / fstp qword` till heltalsskrivningar
kostar det tre råbyte och sparar åtta packade byte i denna kombination.

I DLL innehåller varje grupp två små arrayer om åtta element och
en buffert om 59 684 element. Fyra långa avstånd på 238 736 och
238 768 byte försvinner när de små arrayerna placeras först.
De tre arrayerna börjar då på 0, 32 och 64 byte. Med EBP som
basregister kräver även avståndet noll en avståndsbyte.

För varje sektion läses fortfarande ett startindex i dword.
`lea ebp,[edi+ebp*4]` gör om det till en adress en gång. Fem
`add eax,ebp` försvinner i DLL. Till exempel ändras
`add eax,ebp` följt av `mov eax,[edi+eax*4+238768]` till
`mov eax,[ebp+eax*4+32]`. Den sista förflyttningen av EBP
är 238 800 byte i stället för 59 700 ord. DLL krymper från
293 till 273 råbyte. Sektionsrutinen växer från 71 till 77.

## Mätning

Lokal Fluxerator-shared, 44 100 Hz, 14 spår, OFF 255.
Alla varianter har 3 554 byte initierade data och 14 338 600 byte
BSS i Win32-objektet utan värd. Sektion och DLL är råbyte i
`render_section` och `CODE_4K_DLL_node`. De ingår i `.text`.
Kolumnerna med ≈ är Crinklers uppskattade bidrag för samma intervall.
EXE är den verkliga filstorleken inklusive `tools/play.asm`.
Basens ASM och EXE matchar §127 byte för byte.

| Variant | .text | Sektion | Sektion ≈ | DLL | DLL ≈ | EXE |
|---|---:|---:|---:|---:|---:|---:|
| base | 1 998 | 71 | 56,02 | 293 | 200,86 | 3 070 |
| pointer | 1 993 | 74 | 60,56 | 285 | 198,97 | 3 076 |
| short | 1 986 | 71 | 57,62 | 281 | 193,05 | 3 072 |
| combined | 1 981 | 74 | 60,70 | 273 | 193,82 | 3 075 |
| pointer-far | 1 998 | 74 | 60,69 | 285 | 198,72 | 3 079 |
| short-far | 1 991 | 71 | 56,32 | 281 | 194,43 | **3 067** |
| combined-far | 1 986 | 74 | 61,11 | 273 | 192,37 | 3 076 |
| pointer-integer | 1 996 | 77 | 60,82 | 285 | 197,93 | 3 076 |
| short-integer | 1 989 | 74 | 57,60 | 281 | 190,73 | 3 068 |
| **combined-integer** | **1 984** | **77** | **61,33** | **273** | **192,04** | **3 067** |
| pointer-plain | 2 001 | 77 | 60,74 | 285 | 198,89 | 3 083 |
| short-plain | 1 994 | 74 | 58,59 | 281 | 192,80 | **3 067** |
| combined-plain | 1 989 | 77 | 60,50 | 273 | 194,64 | 3 072 |

`pointer` ändrar bara basen och `short` bara ordningen.
`combined` gör båda. Utan suffix används hela §127-vinnaren.
`far` behåller spårposterna efter röstminnet, `integer` använder
heltal för att nollställa stereoutgången och `plain` gör båda.
Utan arrayändring gav dessa tre alternativ 3 073, 3 082 respektive
3 075 byte i §127.

Ett separat försök att bryta lika längd med heltalsarrayer först
försämrade samtliga åtta berörda resultat. Med suffixen inget,
`far`, `integer` och `plain` blev `short` 3 074, 3 069, 3 071
och 3 075 byte. För `combined` blev det 3 077, 3 079, 3 075 och
3 073 byte. Den incheckade sorteringen är stabil vid lika längd.

## Adresser och gränser

- Alla grupper måste klara beviset i §51.4 innan något flyttas.
  Varje grupp sorteras för sig. Logiskt ID, typ och längd ligger
  kvar. Startvärden flyttas bit för bit med samma position i rätt
  array. Fyllningarna sorteras om före initiering.
- Gränser testas i element före adresseringen. Ogiltig läsning ger
  noll och ogiltig skrivning förbrukar värdet utan att skriva.
  Heltalsvägarna använder samma bas som x87. En sammanslagen
  indexsumma får sätta flaggor bara när dessa inte kan avläsas.
- Delad kod och fortsättningar behåller steget en gång per anrop.
  En indexerad läsning med EBP får inte behandlas som en konstant
  parameter. Projektarrayer, skalära fält och VMOP behåller sina
  adresser.
- Bara `combined-integer` läggs till i ordinarie Extended-sökning.
  §127:s variant finns kvar. Vid osäkerhet uteblir försöket.
  Jämförelsen ryms inom befintlig budget och kan ersätta en senare
  jämförelse när budgeten är full.

## Upprepa försöket

Kör från projektroten i PowerShell 7 med en ny mätkatalog, en
betrodd lokal låt och sökvägen till Crinkler i `SYNTHEN_TEST_CRINKLER`.

```powershell
$env:SYNTHEN_BENCH_SONG = 'Fluxerator/Fluxerator-shared.json'
$env:SYNTHEN_BENCH_OUTPUT = 'target/array-addressing'
cargo test --locked --release --bin synthen measure_array_addressing -- --ignored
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
efter första `ret` med exklusivt slut. Bidragen beror även på
omgivande kod.

De syntetiska testerna kräver ingen låtfil. På Windows kör
`cargo test --release --test array_addressing -- --include-ignored`
för att även kontrollera alla tretton alternativen mot ett oberoende
facit med NASM och Win32.

## Verifiering

Vinnaren länkades separat med `tests/support/render.asm`,
`/SUBSYSTEM:CONSOLE /ENTRY:test_start` och samma packningsflaggor.
Två helrenderingar i samma process klarade anropskontrakt, gränser
och återstart. PCM för 5 968 421 stereosampel matchade §127 med SHA-256
`0e2c73b068a8a4d58fb5ff31d6e8af7305388a030ed64f63d40b450f3795386d`.

Ordinarie packning med `--size-budget 24 --optimize-calls --outline`
gav 174 byggen och två renderingar. Bygge 156 var basen på 3 070
byte och bygge 157 var vinnaren på 3 067 byte,
`vm-math-legacy-mono-arrays-dec-inline-ret+data-FAST-64-1000`.
Den extra jämförelsen tog platsen för den sista
`vm-math-absolute-legacy-x87-copy-11` som kostade 3 436 byte i §127.
Sökningen garanterar inget globalt minimum.

Efter packningsprovet utökades urvalet till att även pröva ny
arraylayout när patchströmmen redan har rätt ordning. Ett syntetiskt
test täcker detta fall. Alla tretton ASM-filer för mätlåten
genererades på nytt och matchade försöket byte för byte.

Vinnarens ASM matchade `combined-integer`. Separat återbygge
med NASM och Crinkler gav samma EXE med SHA-256
`bb3f5d5ef385f4c0c0ff07dad794e18941ad79ba5f55171c17467255c012fdc3`.
