# Fas 47 – DSP-optimering direkt från projektfil

Minsta ASM och Minsta EXE i F6 och CLI kan nu göra samma serie ändringar som tidigare krävde två fristående exempel och en sparad export. Snabb ASM går fortfarande förbi packaren. Exemplen använder samma Rust-källor som den inbyggda sökningen.

## Resultat från projektfiler

| Projekt | Fas 46 JSON | Fas 46 sparad ASM | Fas 47 JSON | Byggen | Packning | Hela jobbet |
|---|---:|---:|---:|---:|---:|---:|
| Fluxerator | 5 827 B | 5 788 B | **5 773 B** | 151 | 332,7 s | 333,1 s |
| Beacon | 1 831 B | 1 781 B | **1 831 B** | 58 | 18,7 s | 31,1 s |

Fluxerator sparar 54 byte direkt från projektfilen och slår målet med 15 byte. Det återstår 1 677 byte till 4 096 och 3 310 byte till [4klangs 2 463 byte med samma värd](coff-sektioner.md). Beacon fick fem nya länkningar av omnumrerad kod. Den minsta blev 1 832 byte. Den tidigare JSON-vinnaren behölls byte för byte. Den äldre Beacon-ASM använder bland annat en kortare WinMM-värd.

Båda vinnarna använder delad kod och data, FAST 64 MB, HASHTRIES 1 och ORDERTRIES 1 000. SizeOfImage var oförändrat 67 352 299 byte, vilket anger virtuell bildstorlek. Inga byggfel. Varje jobb renderade Float32-referensen och den minsta kandidaten i packad testvärd. Hela stereo-PCM matchade, inklusive referensernas SHA256 mot tidigare Synthen-renderingar över 47 747 368 respektive 23 040 000 byte. PowerShell 7 återbyggde båda EXE-filerna byte för byte. Ingen manuell WinMM-uppspelning. Tiderna avser en körning under samtidig belastning. Bygge och ljudkontroll tog 111,1 och 216,1 s för Fluxerator samt 16,1 och 2,6 s för Beacon. Övrig packningstid omfattar bland annat modellens sökning.

## Vilka varianter byggs?

[Länksökningen i fas 46](crinkler-46.md) behåller sina grundbyggen och upp till 32 länkförsök. Den minsta ordinarie grundkandidaten utan experimentell precision eller borttagen avrundning ger också underlag för tre alternativ.

| Namn i rapporten | Ändring |
|---|---|
| `affine` | [Ersätt lämpliga anropsföljder med loopar och bind arbetsbasen i delade rutiner](dsp-44.md). |
| `remap` | [Numrera om opkoder med kostnadsmodellen för patchströmmen](crinkler-43.md) och flytta motsvarande poster i hopptabellen. |
| `remap-affine` | Numrera om först och tillämpa sedan loopar och basbindning. |

Modellen provar två svep med högst 1 024 par per svep. Den uppskattar kostnaden med INSTANT och 4 MB. Slutvalet avgörs av den faktiska EXE-storleken med Crinkler och jämförelsen av hela stereo-PCM. END ligger kvar på plats noll. Omnumreringen avstår vid exempelvis utökade opkoder, fler än 255 tabellposter eller när en literal hämtar sina byte från en annan tabell med `equ`. En ändrad opkod kan annars ändra ett flyttalsvärde. Modellen kontrollerar avbrott mellan parförsöken.

Varje ändrad och unik källa provas med FAST, HASHTRIES 1, HASHSIZE 64 och ORDERTRIES 1 000 på alla tillämpliga layouter. Med enbart delade data provas även 100 ordningsförsök, eftersom det vann för sparad Beacon i fas 46. Som mest tillkommer 3 × 5 byggen. Tillsammans blir det högst 47 utöver grundkandidaterna och den valfria extrabudgeten. De gamla försöken ligger först vid lika storlek. Samma PCM-kontroll, länkmetadata och säkra publicering gäller för alla kandidater.

## Fluxerator med samma länkflaggor

Varje cell visar byte i en färdig WinMM-fil från samma `dsp-direct-kernels-relative`. FAST, HASHTRIES 1, HASHSIZE 64 och ORDERTRIES 1 000 hålls konstanta.

| DSP | Ursprungliga sektioner | Data | Kod | Båda |
|---|---:|---:|---:|---:|
| Oförändrad | 5 943 | 5 887 | 5 868 | 5 827 |
| affine | 5 900 | 5 836 | 5 828 | 5 773 |
| remap | 5 941 | 5 869 | 5 881 | 5 812 |
| remap-affine | 5 891 | 5 863 | 5 826 | 5 788 |

Omnumrering sparade 15 byte med båda sektionsdelningarna för den ursprungliga koden. När basadresser och loopar redan var optimerade kostade samma omnumrering i stället 15 byte. Det är därför användbart att även prova DSP-ändringen ensam. Den här jämförelsen avser storlekar. Packaren ljudkontrollerar kandidater i storleksordning och stannar vid första godkända förbättring.

Exporten från Windows kan innehålla CRLF i inbäddade ASM-mallar och LF i genererad kod. Den första provkörningen missade därför alla tre alternativen. Sökningen normaliserar nu radslut lokalt innan den härleder nya kandidater. De ursprungliga byggena behåller sin källtext.

## Separat försök med align=1

De sex delade datasektionerna och de fristående DSP-rutinerna har redan enbytesjustering. I de två Fluxerator-objekten med båda delningarna var ordinarie `.text` justerad till 16 byte, `.data` och `.bss` till fyra. Åtta kombinationer av sektionsdirektiv på 5 788-byteversionen gav identiska EXE-filer. `align 4` före play_header och `alignb 4` efter vm_spill höjde fortfarande justeringen i NASM-objektet.

För att isolera kravet ändrades endast justeringsfältet i respektive COFF-sektionshuvud till en byte. Samtliga åtta kombinationer per objekt länkades med samma flaggor som ovan. Bara `.data` påverkade resultatet. För remap-affine blev det 5 759 byte (−29), för affine 5 791 (+18). Resultaten gick också att återskapa med NASM genom att ange `section .data align=1` i låt och värd och ersätta värdens `align 4` med `times (($$-$) & 3) db 0x90`. Det behåller den interna utfyllnaden men sänker kravet på sektionens startadress.

Crinklers rapport för filen på 5 759 byte placerade play_header på 0x004234FA, utanför fyrabytegräns. Med en separat `section .winmm data align=4` från play_header blev storlekarna 5 777 respektive 5 775 byte. Om även play_format flyttades med och båda strukturerna låg på fyrabytegräns blev de 5 776 respektive 5 791. Dessa separata storleksprov har inte kvalificerats för ordinarie export. Ingen ändring av värd eller justeringskrav ingår i packaren.

## Reproduktion

Kör i PowerShell 7 på Windows med NASM 3.02, Crinkler 3.0b och Windows SDK 10.0.26100.0 um/x86. Sätt `$c` till Win64-versionen av Crinkler.exe. Projektfilerna är lokala jämförelseunderlag. Välj en ny utdatakatalog.

~~~powershell
cargo build --release
foreach ($n in 'Fluxerator','Beacon') {
    $base = "target/47/$n"
    ./target/release/synthen.exe --pack-exe "$n/$n.json" "$base.exe" --size-budget 0 --crinkler $c
    if ($LASTEXITCODE) { throw "Export misslyckades för $n" }
    Copy-Item "$base.asm" "$base-copy.asm"
    ./tools/build-song.ps1 -Asm "$base-copy.asm" -Crinkler $c
    if ((Get-FileHash "$base-copy.exe").Hash -ne (Get-FileHash "$base.exe").Hash) {
        throw "Avvikande återbygge för $n"
    }
}
~~~
