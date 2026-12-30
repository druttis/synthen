# Export av hundradelar

I två syntetiska projekt blev den packade spelaren **65 respektive 256 byte mindre** med `dsp-percent` än med Float32-referensen. Båda fick bitidentisk stereo vid Win32-rendering. Jämförelsen gäller samma spelare med och utan den nya kodningen. Andra exportvarianter kan fortfarande vinna packarens fullständiga sökning.

## Resultat

Alla storlekar i byte. Patch ingår i Data. Kod, Data och BSS är NASM-objektets sektioner `.text`, `.data` och `.bss` med samma uppspelningsvärd. Crinklers egna totalsiffror efter länkning kan också innehålla bland annat utfyllnad. EXE är den faktiska filstorleken.

| Instanser | Variant | Patch | Kod | Data | BSS | EXE |
|---:|---|---:|---:|---:|---:|---:|
| 16 | Referens | 370 | 990 | 552 | 46 404 | 1 436 |
| 16 | Hundradelar | 178 | 1 055 | 360 | 47 428 | 1 371 |
| 48 | Referens | 1 106 | 990 | 1 512 | 46 916 | 2 044 |
| 48 | Hundradelar | 530 | 1 055 | 936 | 47 940 | 1 788 |

Fyra fält går från fyra byte till en byte per instans. Det sparar 12 byte per instans, totalt 192 respektive 576 byte före packning. Initiering och läsningar kostar 65 kodbyte i båda fallen. Tabellen kräver 1 024 extra byte arbetsminne. I provet med två instanser avstår exportören från kandidaten. Storleksvinsten för en enskild låt beror bland annat på hur många olika patchposter som återstår efter delning och konstantvikning.

## Så fungerar exporten

[Exportören](../src/export/compact_stack/operands/percent.rs) testar varje Float32-kolumn i en delad rutin. Varje värde måste kunna återskapas bitexakt från ett heltal mellan −100 och 100 dividerat med 100. En enda avvikelse räcker för att lämna fältet i fred. Även negativ nolla diskvalificerar fältet. Överlappande läsningar och okända adressuttryck stoppar omskrivningen. Den befintliga avkodningen för /128 är oberoende.

Vid renderstart bygger spelaren en gemensam tabell med 256 Float32-värden. En signerad byte blir täljaren till x87-instruktionen `fidiv` och resultatet avrundas vid lagring i BSS. Multiplikation med ett avrundat 0,01 kan ge fel sista bit. Under uppspelning används byten direkt som index och samma x87-operation som tidigare läser värdet ur tabellen.

Kandidaten behöver täcka uppskattad extra kod inklusive möjliga längre hopp. F6 och CLI jämför sedan den faktiskt packade storleken och verifierar ljudet enligt ordinarie urval. `--export-variants … --dsp` skriver kandidaten när den finns. Snabbexport och Extended använder sina tidigare vägar.

## Reproduktion

Kör från projektroten i PowerShell 7 på Windows med Rust, NASM, Windows SDK x86 och en lokal Crinkler. Ange din egen sökväg.

```powershell
./tools/measure-percent.ps1 -Crinkler 'C:\tools\crinkler30b\Win64\Crinkler.exe' | Format-Table
```

[Projekten](../tests/percent.rs) skapas utan låtfiler. Varje spår använder samma noddefinition med egna parametrar och fyra varierande hundradelsfält. Tillsammans täcker projekten samtliga 201 råvärden. Ett femte fält avviker med ett Float32-steg i sista instansen. En sjätte parameter använder /128. Varje jämförelse omfattar 5 760 stereosample vid 48 kHz. Testvärden kontrollerar även upprepad rendering, vaktord och anropskonvention. Ljudet jämförs med en separat renderingsvärd före packning.

[Mätskriptet](../tools/measure-percent.ps1) lämnar ASM, objektfiler, packloggar och EXE i en ny underkatalog till `target/percent`. Mätningen använde NASM 3.02 med `-Werror -f win32`, [tools/play.asm](../tools/play.asm), Windows SDK 10.0.26100.0 och Crinkler 3.0b Win64 med `/SUBSYSTEM:WINDOWS /ENTRY:play_start /COMPMODE:INSTANT /HASHTRIES:1 /HASHSIZE:4`.
