# Importera 4klang-data som en nodgraf

Kör från projektroten med Python 3.10 eller senare. Konverteraren använder standardbiblioteket och tolkar datadeklarationer i en lokal 4klang-export. Den kör ingen assembler. Välj ett nytt utfilnamn.

```powershell
python -B tools/import_4klang.py song.inc song-graph.json
```

Öppna JSON-filen i Synthen. Om du redan har en import av samma låt med samma ordning på spår, patchar och patterns kan du återanvända namn och färger genom att lägga till `--labels-from tidigare.json`.

## Vad som konverteras

Verktyget riktar sig till samma delmängd som den lokala Fluxerator-importen. Det kräver en röst per instrument, 44,1 kHz, en avslutande global effekt och den förväntade makrosyntaxen i en `.inc`-fil. Det stöder ett urval av ENV, VCO, VCF, FOP, FST, FSTG, FLD, PAN, DLL, ACC och OUT. Exempelvis kan FSTG styra decay på första envelopen hos ett instrument. Andra globala destinationer stöds inte.

## En projekttyp per rutin

Importören skapar en gemensam DSP-definition för varje använd 4klang-rutin i hela projektet, även i FX. Varje instans har egna reglage, kablar och eget tillstånd. Ändra ett reglage för att påverka en instans. Edit DSP påverkar alla instanser av typen. Använd Make Unique om du vill ändra koden för en enskild instans. Äldre importer ändras först när du gör en ny konvertering från originalets `.inc`.

| Projekttyp | Instanser i Fluxerator | Vad som varierar |
|---|---:|---|
| 4K ENV | 20 | Huvud- eller sekundärenvelope, lokal eller fjärrstyrd decay och ADSR-värden |
| 4K VCO | 24 | SINE, TRISAW, PULSE eller NOISE, tonhöjdsmodulering och oscillatorvärden |
| 4K VCF | 20 | LOWPASS, HIGHPASS, BANDPASS eller PEAK, frekvens och resonans |
| 4K DLL | 25 | Delay eller reverb, antal tappar, längder, återkoppling och chorus |
| 4K FOP | 31 | ADDP, MULP, ADDP2 eller LOADNOTE |
| 4K FST | 31 | Direkt modulering, återkoppling eller ett sparat sample |
| 4K FSTG | 1 | Fjärrstyrning av decay |
| 4K FLD | 2 | Konstant med modulation |
| 4K PAN | 14 | Panorering |
| 4K ACC | 2 | AUX eller OUTPUT |
| 4K OUT | 15 | Instrument eller gemensam FX, nivå och sändning |

Det ger 185 instanser och 11 projekttyper mot tidigare 33. DST används inte av låten. Den ursprungliga stacken blir kablar. XCH byter plats på två signaler vid importen. FOP har fasta portar och kopplar vidare ett eller två resultat beroende på operation. Bakåtriktad modulation läser föregående sample exakt en gång. För VCO anger `fm` om tonhöjden beräknas vid anslag eller fortlöpande. Vid ny kabel till pitchMod väljer du Modulated.

### Buffertar

DLL läser ett startindex och ett antal ur originalet. Importören slår upp längderna i 16-bitarstabellen och ger varje instans egna redigerbara samplevärden. Både en och åtta tappar använder samma loop. Varje aktiv tapp har ett eget område i nodens buffert, eget index och egen dämpning. Modulerad läsning gör högst ett omslag. Ligger indexet fortfarande utanför tappens längd blir signalen noll, som i den tidigare importen.

Den längsta enkla fördröjningen i Fluxerator är 59 684 samples. Vid flera tappar får varje tapp 7 460 platser i samma buffert. Första längdreglaget kan ställas högre för enkel delay men begränsas till första tappens kapacitet i flertappsläget. Om åtta lika stora områden inte ryms i den längsta enkla fördröjningen dimensioneras varje område efter längsta använda värdet på samma tapposition. Mycket stora projekt begränsas av Synthens minnesbudget per patch.

### Ljudreferens

Ljudreferensen är den tidigare Synthen-importen. Skillnader mot originalspelaren kan finnas i bland annat tonhöjd, envelopkurvor och radtid. En exporterad EXE innehåller inte tillräckligt med data för den här importvägen.

## Kontroll

```powershell
python -B -m unittest tools.test_import_4klang
./target/release/synthen.exe --export-asm song-graph.json song-graph.asm
./tools/render-pcm.ps1 song-graph.asm song-graph.pcm
Get-FileHash song-graph.pcm
```

Jämför med samma export och precision för den tidigare importen. Pröva sedan [outlining](outlining.md) för att mäta om ytterligare koddelning lönar sig efter packning.

### Resultat för Fluxerator (§48)

Den nya importen bevarade namn, färger, vågformer, filterlägen och alla 60 tapplängder över 15 patchar. Hela stereorenderingen på 47 747 368 byte var bitidentisk med tidigare Synthen-import. Jämförelsen gäller Synthen-versionerna. Ljudet har inte jämförts bitvis med 4klangs egen spelare.

Med samma storleksbudget 0 som i §47 vann `compact-byte-frequency+both-FAST-64-1000` på 5 741 byte mot tidigare 5 773. Av 131 byggen ljudkontrollerades referensen och den minsta kandidaten. Återbygget från ASM gav en byteidentisk EXE. De delade definitionerna sparade tillsammans med övriga importändringar 32 byte. Det återstår 1 645 byte till 4 KiB och 3 278 byte till 4klang-referensen på 2 463 byte. Exportören kan fortfarande specialisera kod efter instansens värden.
