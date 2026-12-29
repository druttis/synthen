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
| 4K DLL | 25 | Delay eller reverb, startindex, antal tappar, återkoppling och chorus |
| 4K FOP | 31 | ADDP, MULP, ADDP2 eller LOADNOTE |
| 4K FST | 31 | Direkt modulering, återkoppling eller ett sparat sample |
| 4K FSTG | 1 | Fjärrstyrning av decay |
| 4K FLD | 2 | Konstant med modulation |
| 4K PAN | 14 | Panorering |
| 4K ACC | 2 | AUX eller OUTPUT |
| 4K OUT | 15 | Instrument eller gemensam FX, nivå och sändning |

Det ger 185 instanser och 11 projekttyper mot tidigare 33. DST används inte av låten. Den ursprungliga stacken blir kablar. XCH byter plats på två signaler vid importen. FOP har fasta portar och kopplar vidare ett eller två resultat beroende på operation. Bakåtriktad modulation läser föregående sample exakt en gång. För VCO anger `fm` om tonhöjden beräknas vid anslag eller fortlöpande. Vid ny kabel till pitchMod väljer du Modulated.

### Delaytabell i Project DSP

Ändra en längd i Project DSP för att påverka alla DLL som använder samma tabellpost. Välj ett annat startindex på en enskild DLL för att byta dess längder. Exempel med påhittade värden i samples följer.

~~~c
const uint16 delayTimes[] = {0, 1000, 33000, 48000};
~~~

Reglaget `delay` är ett nollbaserat index. Med `delay = 2` och `count = 1` används 33 000 samples. I DLL-loopen läser varje aktiv tapp `delayTimes[delay + k]`. Varje tabell måste innehålla minst ett heltal i intervallet 0–65 535. Projektets tabeller får tillsammans innehålla högst 1 024 element. Läsning ger vanlig int. Tilldelning och direkta index utanför tabellen avvisas. Dynamiska index utanför tabellen ger noll. Exportören lagrar varje använd tabell en gång som `dw` och läser den med `movzx`.

Fluxerators 25 DLL delar 31 ord. Fyra av de fem åttatapparsreverben börjar på index 9, det femte på 1. De övriga 20 instanserna använder en tapp var. Originalets `DELAY` och `COUNT` är två byte av åtta per DLL med de aktiva flaggorna för dämpning och chorus. Synthen kan även ha andra operander i sin patchström, bland annat för adressering och signalrouting.

### Buffertar

Varje tapp har eget minnesområde, skrivindex och dämpning. En enkel delay kan använda hela bufferten, 59 684 samples i Fluxerator. Vid flera tappar får varje tapp 7 460 platser. Om åtta lika stora områden inte ryms i den längsta enkla fördröjningen dimensioneras varje område efter längsta använda värdet på samma tapposition. Mycket stora projekt begränsas av Synthens minnesbudget per patch.

Importören avvisar ogiltiga startvärden. Vid senare redigering hoppas en tapp över om längden är noll eller överstiger dess reserverade utrymme. Chorus använder avrundning till närmaste heltal med jämna halvor. Modulerad läsning subtraherar längden högst en gång enligt originalet. Om indexet fortfarande ligger utanför tappens längd ger Synthen noll.

### Kontroll mot Fluxerators 4klang.asm

De aktiva flaggorna i originalets `.inc` avgör vilka grenar som ska jämföras. Importören är avsedd för den här delmängden. Den tolkar inte godtyckliga assemblerdirektiv. För ny import krävs data från `.inc`.

| Rutin | Beteende i importen |
|---|---|
| ENV | Attack och decay når sina gränser och sustain håller nivån. Release kan starta under alla tre stegen. Huvudenvelopen stänger tonen efter sista aktiva samplet. Rösten får leva vidare för DLL-svansar. |
| VCO | Tonhöjden använder faktorn `0x3DAAAAAA` som Float32. Vågformen beräknas direkt. NOISE multiplicerar ett gemensamt frö, initialt 1, med 16007 modulo 2³². x87-instruktionen `fidiv dword` tolkar divisorn `0x80000000` som negativ. Inaktiv VCO ger noll och förbrukar inget brusvärde. |
| VCF | Kvadrerad frekvens och uppdatering av lågpass, högpass och bandpass i ordning. Inaktiv VCF släpper igenom signalen. |
| FOP | ADDP och MULP tar två signaler. ADDP2 summerar två stereopar, XCH byter kablar och LOADNOTE ger noten delad med 128 till och med sista aktiva samplet. Vid bakåtkoppling läser LOADNOTE föregående aktivitetsvärde och aktuell gate. |
| FST, FSTG, FLD | Bipolär omvandling, direkt eller fördröjd modulation och eventuell pop. FSTG skriver decay när källans ton är aktiv. |
| PAN, ACC, OUT | Behåll höger/vänster-ordningen på stacken, separata AUX- och OUTPUT-summor samt nivåer delade med 128. Slutmixen klipps till ±1. |
| DLL | Delad tabell, loop över tappar, chorus, dämpning, återkoppling och DC-filter enligt ovan. |

**Nivån är högre i den nya importen.** Den tidigare extra faktorn 20/64 i slutmixen är borttagen. Äldre JSON-filer är oförändrade. Synthen har kvar egen radtid, Float32-beräkningar och skydd vid extrema vågformsvärden. Originalet använder x87-mellanresultat och 4 973 samples per rad. Över 1 200 rader ger Synthen 821 fler stereoramar.

## Kontroll

```powershell
cargo build --release
$env:SYNTHEN_TEST_EXE = (Resolve-Path ./target/release/synthen.exe).Path
python -B -m unittest tools.test_import_4klang
./target/release/synthen.exe --export-asm song-graph.json song-graph.asm
./tools/render-pcm.ps1 song-graph.asm song-graph.pcm
Get-FileHash song-graph.pcm
```

Med SYNTHEN_TEST_EXE körs även Win32-proven av brus, kanalordning, release under attack och decay, LOADNOTE, VCF, klippning och impulssvar vid 32 768 samples med en och åtta tappar. Jämför den packade kandidatens ljud mot samma imports referensexport. Jämförelse mot äldre projekt kräver att DSP och nivåer är oförändrade.

### Resultat för Fluxerator (§48)

Den nya importen bevarade namn, färger, vågformer, filterlägen och alla 60 tapplängder över 15 patchar. Hela stereorenderingen på 47 747 368 byte var bitidentisk med tidigare Synthen-import. Jämförelsen gäller Synthen-versionerna. Ljudet har inte jämförts bitvis med 4klangs egen spelare.

Med samma storleksbudget 0 som i §47 vann `compact-byte-frequency+both-FAST-64-1000` på 5 741 byte mot tidigare 5 773. Av 131 byggen ljudkontrollerades referensen och den minsta kandidaten. Återbygget från ASM gav en byteidentisk EXE. De delade definitionerna sparade tillsammans med övriga importändringar 32 byte. Det återstår 1 645 byte till 4 KiB och 3 278 byte till 4klang-referensen på 2 463 byte. Exportören kan fortfarande specialisera kod efter instansens värden.

### Resultat för Fluxerator (§49)

Mätt från JSON med storleksbudget 0, NASM 3.02 och Crinkler 3.0b. De två första storlekskolumnerna avser den vanliga ASM-exporten. DLL-operanderna ingår i patchströmmen. Den delade tabellen ligger separat i initierad data.

| Import | DLL-operander | Patchström | Tabell | Packad EXE |
|---|---:|---:|---:|---:|
| §48 | 1 745 B | 3 045 B | – | 5 741 B |
| Enbart tabell och säkra tappgränser | 873 B | 2 173 B | 62 B | 5 771 B |
| Tabell och ändrade rutiner | 800 B | 2 069 B | 62 B | 5 587 B |

Det isolerade tabellprovet behöll föregående DSP och gav samma 47 747 368 PCM-byte som §48. Minsta verifierade variant bland 131 byggen blev `specialized-byte-frequency+both-FAST-64-1000`. Den upprepade längdlistan försvann, men den packade filen växte med 30 byte. Skillnaden i rådata förutsäger alltså inte slutstorleken.

Med de nya rutinerna vann `compact-byte+both-SLOW-64-0` bland 123 byggen. För varje import ljudkontrollerades referensen och den minsta kandidaten. De matchade bitvis inom respektive körning. Återbygget av den slutliga EXE-filen från ASM gav identiska byte. Den slutliga ASM-filen har en kopia av de 31 orden och två läsställen. Projektminnet har bara fyra skrivbara ord för två sändningar, decay och brusfrö. Det återstår 1 491 byte till 4 KiB och 3 124 byte till 4klang-referensen på 2 463 byte.

Originalrenderingen med aktiva sektioner använde en Win32-adapter som sparar x87-tillstånd och fyller den oanvända tomma DST-sektionen med en retur för länkaren. Den gav samma PCM som originalet med sammanslagna sektioner. RMS över båda kanalerna var 0,48883 för 4klang, 0,16519 för §48 och 0,48807 för §49. Andelen samplevärden på ±1 var 5,73 %, 0 % respektive 5,60 %. Nivåerna beskriver hela låten och är inget mått på bitidentiskt ljud mellan spelarna.
