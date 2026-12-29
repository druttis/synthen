# Automatisk länkning med Crinkler

Fas 46 bygger vidare på [förstudien av COFF-sektioner](coff-sektioner.md). Minsta ASM och Minsta EXE i F6 och CLI provar samma länkval. Snabb ASM går utanför sökningen. En enda OBJ innehåller fortfarande både värd och låt. NASM körs med `-Werror -f win32 -p song.asm host.asm -o song.obj`.

## Urval

1. Bygg som tidigare med INSTANT, HASHTRIES 1 och HASHSIZE 4. Behåll alla lyckade grundbyggen, inklusive inlining och extrabudget.
2. Välj den minsta byggda kandidaten utanför precisionsförsöken och försöken med borttagen avrundning (`precision-*`, `*-round`, `*-product`). Jämför ursprunglig layout, delade data, delad kod och båda. Om den minsta filen totalt kommer från en annan källa får även den ett försök med ursprunglig layout, FAST, 64 MB och 1 000 ordningsförsök.
3. Sortera alla lyckade byggen stabilt efter EXE-storlek. Kontrollera först hela Float32-referensen och sedan mindre kandidater från minst till störst tills en ger bitidentisk stereo-PCM. Den packade testvärden använder samma länkval som kandidaten. Den har annan startkod än WinMM och kan få annan sektionsordning. Ett misslyckat försök får aldrig ersätta referensen. Vid lika storlek vinner det tidigare godkända bygget.

| COMPMODE | HASHSIZE i MB | ORDERTRIES |
|---|---:|---|
| INSTANT | 4 eller 64 | 0 |
| FAST | 4 | 0 |
| FAST | 48 | 100 |
| FAST | 64 | 0, 100 eller 1 000 |
| SLOW | 64 | 0 |

HASHTRIES är alltid 1. Grundbygget täcker redan INSTANT 4 för ursprunglig layout. Det blir högst 4 × 8 − 1 + 1 = 32 extra byggen, även med `--size-budget 0`. Länksökningen debiteras inte den budgeten. Urvalet kan missa en kandidat som bara blir konkurrenskraftig efter omlänkning.

Datadelning tillåts vid sequences, note_pattern_pool, voice_bases, array_bases, array_sizes och patches_data. Patchströmmen, literalpoolen och BSS behåller sina interna avstånd. När en literal delar tabellens byte med `equ` hoppas datadelningen över för att behålla adressen relativt vm_tmp. Koddelning görs vid numrerade node- och kernel-rutiner efter retur eller ovillkorligt hopp till vm_next. Makron, villkor, fortsättningsetiketter och genomfall får inga egna gränser.

## Återbygge

Den sparade ASM-filen innehåller sektionsdirektiven. Kommentaren `; synthen-link: both FAST 64 1000` anger layout, COMPMODE, HASHSIZE och ORDERTRIES. Rust och PowerShell accepterar endast en sådan rad med en känd kombination. Utan den gäller äldre flaggor. `; synthen-host: small` väljer fortfarande den korta WinMM-värden. Ett redan märkt enskilt underlag återbyggs utan en ny länksökning.

## Reproduktion

Kör i PowerShell 7 på Windows med NASM 3.02, Crinkler 3.0b och Windows SDK 10.0.26100.0 um/x86. Sätt `$c` till sökvägen till Win64-versionen av Crinkler.exe. Låtarna och äldre exporter är lokala jämförelsefiler. Välj nya utfilnamn och använd bara betrodd ASM eftersom testvärden kör maskinkoden. Exemplet använder en enda grundkandidat och kontrollerar även ett nytt Rust-bygge av sparad ASM.

~~~powershell
cargo run --release --example pack_saved -- Fluxerator/Fluxerator-44.asm target/46/flux.exe $c
cargo run --release --example pack_saved -- Beacon/Beacon-43.asm target/46/beacon.exe $c
cargo build --release
foreach ($n in 'Fluxerator','Beacon') {
    ./target/release/synthen.exe --pack-exe "$n/$n.json" "target/46/$n-json.exe" --crinkler $c --size-budget 0
}
foreach ($n in 'flux','beacon','Fluxerator-json','Beacon-json') {
    Copy-Item "target/46/$n.asm" "target/46/$n-copy.asm"
    ./tools/build-song.ps1 -Asm "target/46/$n-copy.asm" -Crinkler $c
    if ((Get-FileHash "target/46/$n-copy.exe").Hash -ne (Get-FileHash "target/46/$n.exe").Hash) {
        throw "Avvikande återbygge för $n"
    }
}
~~~
