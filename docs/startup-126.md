# Kompakt initiering av Win32-spelaren

**Fluxerator-shared krymper från 3 120 till 3 096 byte med Crinkler.**
Spelaren använder samma blandade patchström som i [§125](patch-columns-125.md).
Vinnaren sparar 39 råbyte i startrutinen och fyra i en konstant i
`.text`. Initierade data och BSS är lika stora som tidigare.

## Var byten försvann

- Spegel, literalkopiering och nollställning går från 65 till 48 råbyte.
  Med DF noll läser ESI patchströmmen framåt. Efter sista teckenutökade
  byten står ESI redan vid literalerna i samma COFF-sektion. EDI går
  från `normalized` till `literal_0` med `scasd` efter varje lagring.
  Instruktionen läser ordet som just skrevs och `loop` ignorerar flaggorna.
  ECX är nu noll. `mov cl,17` och `rep movsd` kopierar de 17 literalerna
  bit för bit. EDI står då vid `vm_tmp` och `rep stosb` nollställer
  resten fram till `syn_bss_end`. Slumpfrö och övriga startvärden skrivs
  efteråt. Varje rendering skriver över hela spegeln, även privata platser.
- Fyra startvärden går från 50 till 28 råbyte. Ett heltal får värdet ett
  med `inc` direkt i nollat projektminne. Ett separat värde skrivs direkt
  på sin adress. Två intilliggande 1,0 delar laddning och skrivs med två
  `stosd`. Längre följder använder `rep stosd`. Bara identiska bitmönster
  inom samma område slås ihop.
- Skalan 1/128 finns redan som `0x3c000000` vid `vm_literal_source+40`.
  En symbol för denna plats ersätter den separata konstanten. Saknas en
  exakt träff behålls den egna konstanten.

## Mätning

Lokal Fluxerator-shared, 44 100 Hz, OFF 255. Råstorlekar i byte från
Win32-objektet utan värd. Start ingår i `.text`, från `_synthen_render`
till och med första `ret`. Start ≈ är Crinklers uppskattade bidrag för
samma intervall, exklusive tabeller och konstanter. EXE är hela den
länkade filen med `tools/play.asm`. BSS är 14 338 596 byte i alla prov.

| Variant | .text | Data | Start | Start ≈ | EXE |
|---|---:|---:|---:|---:|---:|
| mixed | 2 076 | 3 554 | 149 | 118,63 | 3 120 |
| direct | 2 054 | 3 554 | 127 | 114,41 | 3 115 |
| table | 2 039 | 3 586 | 112 | 99,80 | 3 120 |
| reverse | 2 072 | 3 554 | 145 | 115,00 | 3 120 |
| forward | 2 063 | 3 554 | 136 | 110,38 | 3 119 |
| joined | 2 058 | 3 554 | 131 | 106,20 | 3 109 |
| scale | 2 072 | 3 554 | 149 | 118,71 | 3 118 |
| direct-scale | 2 050 | 3 554 | 127 | 114,18 | 3 118 |
| reverse-direct | 2 050 | 3 554 | 123 | 108,90 | 3 114 |
| reverse-scale | 2 046 | 3 554 | 123 | 109,43 | 3 111 |
| forward-direct | 2 041 | 3 554 | 114 | 101,28 | 3 106 |
| forward-scale | 2 037 | 3 554 | 114 | 101,64 | 3 105 |
| joined-direct | 2 036 | 3 554 | 109 | 97,02 | 3 109 |
| joined-scale | 2 032 | 3 554 | 109 | 98,81 | 3 101 |
| joined-table | 2 021 | 3 586 | 94 | 87,67 | 3 117 |
| wide-alone | 2 037 | 3 554 | 110 | 98,96 | 3 103 |
| **wide** | **2 033** | **3 554** | **110** | **99,32** | **3 096** |

`reverse` går baklänges efter nollställning. `forward` använder en
sammanhängande målbuffert och `joined` placerar även källorna intill
varandra. `direct` använder direkta skrivningar och fyllningar.
`scale` utan prefix delar bara skalan. Med prefix ingår även `direct`.
`wide` utgår från `joined-scale` och ersätter `lodsb / cbw` och
`fild word` med `movsx / inc esi` och `fild dword`. Det kostar en extra byte i objektet
men sparar fem packade byte. `wide-alone` har egen skala.

Tabellen för glesa skrivningar kostar 32 byte för fyra adress- och
värdepar. Trots kortast start ger `joined-table` 21 byte större EXE än
`wide`. Ett separat försök att adressera via EBP sparade två råbyte
utan att slå 3 096 byte. Endast den vinnande metoden går vidare till
den ordinarie sökningen.

## Sökning och avgränsning

Ett extra alternativ för Extended med en röst delar befintlig budget
med övriga jämförelser enligt §46.2. När budgeten är full kan en
lägre prioriterad jämförelse falla bort. Basalternativet finns kvar.
Vid osäker placering eller saknad literalpool prövas enbart direkta
startvärden med vanlig spegel om underlaget tillåter det. Variabla
spillområden och avkodare behåller ordinarie start. En tabell med
fler än 256 skrivningar prövas aldrig. Snabbexport och Float32 får
inga nya alternativ.

## Upprepa försöket

Kör i PowerShell 7 från projektroten med en ny mätkatalog, en lokal
låt och sökvägen till Crinkler i `SYNTHEN_TEST_CRINKLER`.

```powershell
$env:SYNTHEN_BENCH_SONG = 'Fluxerator/Fluxerator-shared.json'
$env:SYNTHEN_BENCH_OUTPUT = 'target/startup'
cargo test --locked --release --bin synthen measure_startup -- --ignored
if ($LASTEXITCODE) { throw 'ASM generation failed' }
foreach ($file in Get-ChildItem -LiteralPath $env:SYNTHEN_BENCH_OUTPUT -Filter *.asm) {
    ./tools/build-song.ps1 -Asm $file.FullName -Crinkler $env:SYNTHEN_TEST_CRINKLER
}
Get-ChildItem -LiteralPath $env:SYNTHEN_BENCH_OUTPUT -Filter *.exe | Select-Object Name,Length
```

NASM 3.02, Crinkler 3.0b, Windows SDK 10.0.26100.0 um/x86,
`/COMPMODE:FAST /HASHTRIES:1 /HASHSIZE:64 /ORDERTRIES:1000`.
Använd `nasm -Werror -f win32` separat för råstorlekar och
`/REPORT:fil.html` för kostnader. Beräkna startbidraget med
[rapportläsaren](../tools/crinkler_report.py) och
`units(start, slut) / (8 * precision)` med exklusivt slut.

Den ordinarie packningen med `--size-budget 24 --optimize-calls --outline`
valde `vm-math-legacy-mono-startup-dec-inline-ret+data-FAST-64-1000`
efter 174 byggen och två renderingar. Inga byggen misslyckades.
Sökningen är begränsad och ger ingen garanti för ett globalt minimum.

## Återbygge och rendering

Vinnande ASM matchade `wide` byte för byte. Efter de sista
gränskontrollerna genererades alla 17 varianter igen med oförändrad
ASM. En separat NASM- och Crinkler-länkning av vinnarens ASM gav
samma EXE med SHA-256
`8ea3ed0a36493f8feb5915dcba47c49178cb50dc18cf6ef2e5d859307c9af826`.

Med `tests/support/render.asm`, `/SUBSYSTEM:CONSOLE /ENTRY:test_start`
och samma packningsflaggor kontrollerades två körningar i samma process,
anropskontrakt och buffertgränser. Alla 5 968 421 stereosampel var
ändliga och signalen skild från tystnad. PCM-strömmen matchade §125
med SHA-256 `0e2c73b068a8a4d58fb5ff31d6e8af7305388a030ed64f63d40b450f3795386d`.

De syntetiska Win32-proven behöver ingen extern låt. Kör dem med
`cargo test --release --lib export::startup -- --include-ignored`
och `cargo test --release --test startup -- --include-ignored`.
