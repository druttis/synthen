# Automatisk länkning med Crinkler

Fas 46 bygger vidare på [förstudien av COFF-sektioner](coff-sektioner.md). Minsta ASM och Minsta EXE i F6 och CLI provar samma länkval. Snabb ASM går utanför sökningen. En enda OBJ innehåller fortfarande både värd och låt. NASM körs med `-Werror -f win32 -p song.asm host.asm -o song.obj`.

## Mätning

| Indata | Samma kandidat före länkförsök, B | Vinnare, B | Sparat, B | Layout | ORDERTRIES | Byggen | Packning, s |
|---|---:|---:|---:|---|---:|---:|---:|
| Fluxerator-44.asm | 6 432 | **5 788** | 644 | kod och data | 1 000 | 32 | 459,3 |
| Fluxerator.json | 6 501 | **5 827** | 674 | kod och data | 1 000 | 136 | 674,8 |
| Beacon-43.asm | 1 892 | **1 781** | 111 | data | 100 | 32 | 23,6 |
| Beacon.json | 1 956 | **1 831** | 125 | kod och data | 1 000 | 53 | 25,9 |

Alla vann med FAST, HASHSIZE 64 och HASHTRIES 1. Kolumnen före länkförsök visar samma grundkandidat med ursprungliga flaggor och sektioner. Den är en storleksmätning, ingen separat ljudverifierad vinnare från en äldre version. För JSON valdes `dsp-direct-kernels-relative` respektive `dsp-swap-kernels`. Deras Float32-referenser var 7 076 och 1 984 byte. Båda ASM-filerna från tidigare faser innehåller redan andra optimeringar. Beacon-43 använder även kort WinMM-värd. Skillnaderna 39 och 50 byte mellan raderna för respektive låt kommer därför från olika underlag.

Från Fluxerator.json återstår 1 731 byte till 4 096 och 3 364 till 4klangs 2 463 med gemensam värd i förstudien. Från sparad ASM är avstånden 1 692 och 3 325 byte. Den senare EXE-filen matchar förstudiens SHA256 exakt. Nästa jämförelse bör pröva [fas 44:s kombination](dsp-44.md) direkt vid projektkompilering och mäta den under samma länkval.

**Minne.** PE-fältet SizeOfImage blev 67 352 299 byte för alla fyra vinnare. De äldre EXE-filerna hade 53 524 203 respektive 23 312 107 byte. Det är virtuellt adressutrymme. Fysiskt arbetsminne mättes inte. För Fluxerator-44 gav FAST 48 MB med 100 försök och båda delningarna 5 803 byte på disk. Det är 15 byte mer än vinnaren med drygt 13 MiB mindre virtuell bild enligt förstudien. Packaren prioriterar minsta verifierade fil.

**Tid.** Ett jobb per rad med budget 0 utan extra inlining eller outlining. Bygge och ljudkontroll tog 193,4 och 265,9 s för sparad Fluxerator, 382,0 och 292,5 s för projektet. För Beacon var tiderna 18,2 och 5,3 s respektive 20,3 och 5,6 s. Total CLI-tid inklusive projektkompilering var 675,4 respektive 45,5 s. Mätningarna överlappade andra byggen och renderingar, särskilt vid grundsökningen för Fluxerator.json. Tiderna är observationer under belastning.

**Verifiering.** Inga byggfel. Varje jobb renderade två gånger, referensen och den minsta kandidaten. De matchade över hela bufferten, inklusive mot [tidigare referenser](crinkler-43.md) via SHA256. Fluxerator hade 47 747 368 PCM-byte och Beacon 23 040 000. Rust återbyggde vinnarna från de sparade underlagen byte för byte. PowerShell 7 återbyggde samtliga fyra vinnare och äldre Beacon utan länkmetadata exakt. Ett separat Minsta ASM-jobb från Beacon.json med slutkoden gav exakt samma ASM som Minsta EXE och skapade ingen EXE. Ingen manuell uppspelning i WinMM. Mätningarna gäller Synthen mot dess egen referens.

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
