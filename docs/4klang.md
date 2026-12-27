# Importera 4klang-data som en nodgraf

Kör från projektroten med Python 3.10 eller senare. Konverteraren använder standardbiblioteket och tolkar datadeklarationer i en lokal 4klang-export. Den kör ingen assembler. Välj ett nytt utfilnamn.

```powershell
python -B tools/import_4klang.py song.inc song-graph.json
```

Öppna JSON-filen i Synthen. Om du redan har en import av samma låt med samma ordning på spår, patchar och patterns kan du återanvända namn och färger genom att lägga till `--labels-from tidigare.json`.

## Vad som konverteras

Verktyget riktar sig till samma delmängd som den lokala Fluxerator-importen. Det kräver en röst per instrument, 44,1 kHz, en avslutande global effekt och den förväntade makrosyntaxen i en `.inc`-fil. Det stöder ett urval av ENV, VCO, VCF, FOP, FST, FSTG, FLD, PAN, DLL, ACC och OUT. Exempelvis kan FSTG styra decay på första envelopen hos ett instrument. Andra globala destinationer stöds inte.

Stacken blir kablar. Ett byte av ordning med XCH kräver ingen egen nod. Noder av samma typ delar DSP-källa, med separata parametrar och eget tillstånd. Modulation bakåt i grafen använder föregående sample. Enkla delaynoder reserverar upp till 65 535 sampel vardera för att olika längder ska kunna dela kod. För kompatibilitet med den äldre importen ger läsning utanför den logiska bufferten efter ett omslag noll.

Ljudreferensen är den tidigare Synthen-importen. Skillnader mot originalspelaren kan finnas i bland annat tonhöjd, envelopkurvor och radtid. En exporterad EXE innehåller inte tillräckligt med data för den här importvägen.

## Kontroll

```powershell
python -B -m unittest tools.test_import_4klang
./target/release/synthen.exe --export-asm song-graph.json song-graph.asm
./tools/render-pcm.ps1 song-graph.asm song-graph.pcm
Get-FileHash song-graph.pcm
```

Jämför med samma export och precision för den tidigare importen. Pröva sedan [outlining](outlining.md) för att mäta om ytterligare koddelning lönar sig efter packning.
