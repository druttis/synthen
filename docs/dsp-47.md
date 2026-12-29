# Fas 47 – DSP-optimering direkt från projektfil

Minsta ASM och Minsta EXE i F6 och CLI kan nu göra samma serie ändringar som tidigare krävde två fristående exempel och en sparad export. Snabb ASM går fortfarande förbi packaren. Exemplen använder samma Rust-källor som den inbyggda sökningen.

## Vilka varianter byggs?

[Länksökningen i fas 46](crinkler-46.md) behåller sina grundbyggen och upp till 32 länkförsök. Den minsta ordinarie grundkandidaten utan experimentell precision eller borttagen avrundning ger också underlag för tre alternativ.

| Namn i rapporten | Ändring |
|---|---|
| `affine` | [Ersätt lämpliga anropsföljder med loopar och bind arbetsbasen i delade rutiner](dsp-44.md). |
| `remap` | [Numrera om opkoder med kostnadsmodellen för patchströmmen](crinkler-43.md) och flytta motsvarande poster i hopptabellen. |
| `remap-affine` | Numrera om först och tillämpa sedan loopar och basbindning. |

Modellen provar två svep med högst 1 024 par per svep. Den uppskattar kostnaden med INSTANT och 4 MB. Slutvalet avgörs av den faktiska EXE-storleken med Crinkler och jämförelsen av hela stereo-PCM. END ligger kvar på plats noll. Omnumreringen avstår vid exempelvis utökade opkoder, fler än 255 tabellposter eller när en literal hämtar sina byte från en annan tabell med `equ`. En ändrad opkod kan annars ändra ett flyttalsvärde. Modellen kontrollerar avbrott mellan parförsöken.

Varje ändrad och unik källa provas med FAST, HASHTRIES 1, HASHSIZE 64 och ORDERTRIES 1 000 på alla tillämpliga layouter. Med enbart delade data provas även 100 ordningsförsök, eftersom det vann för sparad Beacon i fas 46. Som mest tillkommer 3 × 5 byggen. Tillsammans blir det högst 47 utöver grundkandidaterna och den valfria extrabudgeten. De gamla försöken ligger först vid lika storlek. Samma PCM-kontroll, länkmetadata och säkra publicering gäller för alla kandidater.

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
