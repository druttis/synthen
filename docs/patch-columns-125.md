# Separata opkoder och operandkolumner

**Den blandade strömmen vinner med 3 120 byte.** Bästa alternativet
grupperar samma fält inom varje opkod och kostar 96 byte mer. Den
ordinarie sökningen behåller samma kandidater och länkningsbudget.
Mätvägen kan köras separat på andra lokala låtar.

## Mätning

Fluxerator-shared, 44 100 Hz, OFF 255. Samma instansordning, inbakade
slotadresser, spegelminne och inlining som [vinnaren i §124](register-lifetimes-124.md).
Alla varianter har 286 opkodsbyte och 1 051 operandbyte. Tabellen anger
råbyte i NASM-objektet utan värd, uppskattad kostnad för patchdata i
Crinklers rapport samt den faktiska EXE-filen med `tools/play.asm`.
Patchkolumnen ingår i initierade data och inkluderar all metadata.

| Layout | .text | Data | BSS | Patch | Patch, packat ≈ | EXE | Δ EXE |
|---|---:|---:|---:|---:|---:|---:|---:|
| mixed | 2 076 | 3 554 | 14 338 596 | 1 337 | 765,93 | **3 120** | 0 |
| direct | 2 095 | 3 584 | 14 337 572 | 1 367 | 856,64 | 3 221 | +101 |
| short | 2 095 | 3 569 | 14 337 512 | 1 352 | 860,32 | 3 226 | +106 |
| short-coff | 2 095 | 3 569 | 14 337 512 | 1 352 | 853,50 | 3 225 | +105 |
| rows | 2 112 | 3 676 | 14 339 933 | 1 459 | 866,55 | 3 249 | +129 |
| rows-coff | 2 112 | 3 676 | 14 339 933 | 1 459 | 854,44 | 3 240 | +120 |
| fields | 2 134 | 3 676 | 14 339 933 | 1 459 | 855,85 | 3 265 | +145 |
| typed | 2 167 | 3 676 | 14 339 933 | 1 459 | 786,85 | 3 216 | +96 |

### Direktläsning

`direct` lagrar en separat opkodström. Dispatch håller nästa
opkodposition på stacken och ESI pekar på operanderna. Det kostar
19 kodbyte och två byte per segment för startpositionen. Spegeln blir
mindre eftersom opkoderna ligger utanför den. `short` flyttar det
längsta segmentet sist i opkodströmmen. Största startpositionen blir
253 i stället för 276. Alla 15 adresser ryms då i en byte. Spelordningen
är densamma. Filen växer ändå fem byte. Suffixet `-coff` innebär att
operanderna får en egen COFF-sektion som Crinkler kan placera fritt.

### Återställning vid start

Övriga försök bygger upp den ursprungliga blandade strömmen efter
nollställningen, före normalisering och vid varje rendering. Det
kostar ytterligare 1 337 byte i BSS. Varje opkod får en breddbyte.
Tabellen sträcker sig till högsta använda kod, här 122 byte inklusive
nollor för inbakade adresser. `VMOP_ACTIVE` har två olika längder.
Ett ledigt bytevärde som saknas även bland operanderna blir ett
tillfälligt alias för den andra längden. Avkodaren återställer rätt ID.

- `rows` läser operandposter i anropsordning med `rep movsb`.
- `fields` läser först operand noll från alla poster där den finns,
  sedan operand ett och så vidare.
- `typed` gör samma sak inom varje lagrad opkod. Därmed ligger
  exempelvis samma reglage från olika instanser intill varandra.

| Layout | Ny kod, rå | Ny kod ≈ | Breddtabell ≈ | Opkoder ≈ | Operander ≈ |
|---|---:|---:|---:|---:|---:|
| rows | 36 | 32,65 | 11,91 | 121,96 | 732,68 |
| rows-coff | 36 | 32,31 | 13,12 | 126,00 | 715,32 |
| fields | 58 | 55,40 | 12,53 | 121,85 | 721,48 |
| typed | 91 | 80,22 | 12,65 | 121,20 | 653,00 |

Med `typed` kostar operanderna uppskattningsvis 79,68 byte mindre
än i `rows`. Men opkoder och operander tillsammans kostar fortfarande
cirka 774,20 byte, jämfört med 765,93 för hela den blandade strömmen.
Därtill kommer breddtabell och avkodning. Dessa bidrag beror på
övriga byte i filen och kan inte användas som exakta besparingar.

## Upprepa försöket

Kör från projektroten i PowerShell 7 med en ny katalog, en betrodd lokal
låt och sökvägen till Crinkler i `SYNTHEN_TEST_CRINKLER`.

```powershell
$env:SYNTHEN_BENCH_SONG = 'Fluxerator/Fluxerator-shared.json'
$env:SYNTHEN_BENCH_OUTPUT = 'target/columns'
cargo test --locked --release --bin synthen measure_patch_columns -- --ignored
if ($LASTEXITCODE) { throw 'ASM generation failed' }
foreach ($file in Get-ChildItem -LiteralPath $env:SYNTHEN_BENCH_OUTPUT -Filter *.asm) {
    ./tools/build-song.ps1 -Asm $file.FullName -Crinkler $env:SYNTHEN_TEST_CRINKLER
}
Get-ChildItem -LiteralPath $env:SYNTHEN_BENCH_OUTPUT -Filter *.exe | Select-Object Name,Length
```

NASM 3.02, Crinkler 3.0b, Windows SDK 10.0.26100.0 um/x86,
`/COMPMODE:FAST /HASHTRIES:1 /HASHSIZE:64 /ORDERTRIES:1000`.
För råstorlek, assemblera varje ASM separat med `nasm -Werror -f win32`.
Vid rapportlänkning lägg till `/REPORT:fil.html` på samma länkkommando.
Använd [rapportläsaren](../tools/crinkler_report.py) och summera
`units(start, start + size) / (8 * precision)` från början av .sd5
och eventuell .sd6 med respektive objektsektions faktiska längd.
Uteslut länkarens utfyllnad. Avkodaren börjar direkt efter `rep stosb` och slutar
före `xor ecx, ecx` två byte före `_synthen_render.normalize`.

Mätningen stöder enbytesopkoder, inklusive hela det inbakade
slotintervallet. Vid osäkerhet uteblir berörda alternativ. Exempel är
fler än ett nödvändigt alias, saknat ledigt bytevärde och mer än
64 × 1 024² postbesök i avkodaren. `typed` avstår även vid 255
operandbyte eftersom dess kolumnräknare jämförs som byte.

## Verifiering

Varje variant länkades även med `tests/support/render.asm` och samma
Crinkler-flaggor med `/SUBSYSTEM:CONSOLE /ENTRY:test_start`.
Värden renderade två gånger och kontrollerade anropskontrakt,
buffertgränser och upprepbarhet. Alla åtta gav 5 968 421 stereosampel,
ändliga värden och signal skild från noll. Samma SHA-256 för alla PCM-strömmar
var `0e2c73b068a8a4d58fb5ff31d6e8af7305388a030ed64f63d40b450f3795386d`.
Basens EXE matchade §124 byte för byte. Syntetiska prov i
`export::countdown::columns` och `tests/patch_cursor.rs` kräver ingen
extern låt. På Windows körs även renderingsproven med
`cargo test --release --test patch_cursor -- --include-ignored`.
