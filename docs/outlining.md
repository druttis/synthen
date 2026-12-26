# Delning av återkommande DSP-kod

Kör i PowerShell 7 från projektroten med samma verktyg som för [packning](../demos/README.md). Välj en ny katalog för varje ASM-export.

```powershell
cargo build --release --locked
$crinkler = 'C:\tools\crinkler30b\Win64\Crinkler.exe'
$Song = 'demos/songs/song.json'
./target/release/synthen.exe --export-variants $Song target/variants --outline
./tools/pack-song.ps1 -Song $Song -Output target/song.exe -Crinkler $crinkler -Outline
./tools/measure-outlining.ps1 -Song $Song -Crinkler $crinkler -Runs 5
```

F6 och standardexporten är oförändrade. Med `--outline` får varje grundvariant högst två extra ASM-filer. Uteblivna träffar och identiska extrafiler hoppas över. Ange vid behov `--extended` sist eller använd `-ExtendedPrecision` i skripten.

* `-outline.asm` delar identiska följder av 6–32 instruktioner.
* `-param.asm` delar följder av 10–32 instruktioner med en varierande adress till exempelvis en konstant eller en röstplats. Anroparen sparar EAX, laddar adressen och återställer EAX efter anropet.

Sökningen går över nodgränser i den meningen att skilda noder kan dela en rutin. Varje träff måste ligga inom ett rakt kodblock med kända x87-instruktioner. Längre sekvenser får förtur. Sökningen begränsas till 16 384 nycklar per längd och 128 rutiner per kandidat. Bedömningen av rå kodstorlek är en uppskattning. Packaren väljer den minsta verkliga EXE-filen och ger ordinarie varianter företräde vid lika storlek. Med `-OptimizeCalls` provas även inlining av de nya rutinerna.

## Resultat med normal precision

Varje cell visar byte efter Crinkler och median i millisekunder för fem renderingar efter två uppvärmningsvarv. Tiderna gäller Win32-testspelaren före packning. De omfattar varken uppackning eller uppspelning.

| Låt | Bas | Stereoramar | Ursprunglig | Exakt | Parametriserad |
|---|---|---:|---:|---:|---:|
| song.json | specialized | 737 280 | 2 210 / 712,23 | 2 262 / 626,30 | 2 220 / 708,75 |
| Relay-Room.json | specialized | 847 058 | 3 665 / 655,09 | 3 793 / 660,43 | 3 726 / 655,54 |
| Relay-Room.json | compact | 847 058 | 3 670 / 672,76 | 3 788 / 678,24 | 3 720 / 684,65 |

Alla tre jämförelser gav bitidentiskt stereoljud mot respektive bas. Grundvarianterna vann på storlek. Crinkler kan redan komprimera upprepade instruktioner effektivt. Tiderna varierade mellan körningar, särskilt för song.json, så underlaget räcker inte för att hävda en generell hastighetsvinst.

Mätverktyget skriver `results.csv` i en ny katalog under `target` med anropsställen, tider och SHA-256 för sista renderingens ljud. Det mäter varje unik extra källa mot dess bas samt alltid specialized. Använd packningsskriptet för att välja vinnare bland samtliga baser.
