# Synthen

Synthen är en tracker med en modulär synth. [Hämta Early Access för Windows x64](https://github.com/druttis/synthen/releases/tag/v0.1.0-early-access.2), packa upp ZIP-filen och starta `Synthen.exe`. Öppna `demos/songs/song.json` och tryck på mellanslag för att spela eller stoppa låten.

## Maskinkod i editorn

På Windows x64 kompilerar den senaste källkoden DSP i bakgrunden. Du kan ändra reglage medan toner och effekter fortsätter klinga. [Körning och mätning](docs/native-dsp.md) beskriver hur du jämför med referens-VM.

## Trackern

I [Switchyard](demos/songs/Switchyard.json) spelar trummor och bas i 172 BPM. Till vänster ser du låtens fyra patterns. I mitten redigerar du noter och anslagsstyrka för varje spår. [Lyssna på Switchyard](demos/audio/Switchyard.mp3) eller [utforska fler demolåtar](demos/Three-Tracks.md).

![Switchyard i trackern med basnoten D-2 markerad i spåret Tunnel](docs/screenshots/tracker.png)

## Global för hela låten

I den senaste källkoden kan en oscillator styra flera spår och effekter samtidigt. Öppna [Shared Motion](demos/songs/Shared-Motion.json) och välj **Global → Edit**. Ändra Hz för att höra hur båda strängarna följer samma puls. [DSP-guiden](docs/dsp.md) visar hur Global Output och Global Input kopplas ihop.

## Verktygsraden

**Open Song** och **Save Song** gäller hela låten. **Play/Stop** (F5) fortsätter att fungera när du byter flik. Välj **Tracker** för att redigera noter, **Instrument** för det valda spårets patch, **Global** för signaler före spåren och **FX** för effektkedjor och Master. I patchvyn finns separata knappar för att öppna och spara en enskild patch.

## Patchdesignern

I den senaste källkoden finns [en fabriksbank med nio patchar och två nya låtar](demos/factory/README.md). Välj **Instrument** och sök i nodbiblioteket till vänster eller välj en kategori. Dra en nod till grafen. Klicka på stjärnan för att spara en favorit och högerklicka för att ändra bild eller taggar. Med **mellanslag** kan du också söka direkt vid pekaren. De nya noderna kräver en nyare version än Early Access 2.

Välj **Instrument** eller tryck **F2** för att redigera det valda spårets instrument. Dubbelklicka på en kompakt nod för att justera parametrarna i [noddialogen](docs/screenshots/node-dialog.png). Klicka på namnet i rubriken och tryck **Enter** för att döpa om typen i hela projektet. Med **Esc** stänger du noddialogen och behåller reglageändringarna. Tryck **F5** före dubbelklicket för att lyssna på låten medan du ändrar ljudet.

**Edit DSP** ändrar alla instanser av typen, även i andra instrument och effekter. Varje instans har egna reglage och kablar. Välj **Make Unique** före redigering om du bara vill ändra den valda noden. Sidfoten visar hur många instanser som berörs. **Shared code** räknar andra typer som har samma DSP men redigeras separat. Läs mer om [delade typer](docs/dsp.md#delade-nodtyper).

**Nodfärgerna visar signalflödet.** Gröna noder har bara utgångar, gula har både ingångar och utgångar, röda har bara ingångar och blå saknar båda. Räkna de runda portarna. En diamant är en modulationsingång (`modin`) och ger noden en klarare nyans. Kablarna följer färgen på noden de kommer från.

![Kompakta noder i instrumentvyn med Osc och ADSR kopplade till Mul och vidare till Mono Out](docs/screenshots/patch.png)

## Export

[Se ljudjämförelser och packade filstorlekar](docs/library-verification.md) för de medföljande låtarna och läs hur du upprepar mätningarna.

I senaste källkoden öppnar **F6** exportdialogen. Tryck Enter för **Snabb ASM** med standardprecision. Det fungerar utan externa verktyg.

- **Minsta ASM** sparar källkoden till den minsta verifierade spelaren.
- **Minsta EXE + ASM** sparar både Win32-spelaren och dess källkod.

Båda storlekslägena mäter den packade EXE-filen. De kräver NASM i `PATH`, Windows SDK med x86-bibliotek och [Crinkler 3.0b](https://github.com/runestubbe/Crinkler/releases). Välj `Crinkler.exe` med **Bläddra** eller lägg programmet i `PATH`. Dialogen visar vad som saknas. Inga skript behövs för den inbyggda packningen.

Samma sökning finns i kommandoraden. Se [exportguiden](demos/README.md#inbyggd-packning) för inställningar, resultat och ljudkontroll.

```powershell
./target/release/synthen.exe --pack-exe demos/songs/song.json target/song.exe --crinkler 'C:\tools\crinkler30b\Win64\Crinkler.exe' --size-budget 100 --optimize-calls --outline
```

Storlekslägena jämför automatiskt [direktkod och DSP-bytekod](docs/compact-dsp.md). Outlining kan även dela DSP-block med flera olika operander. Se [delning av DSP-kod](docs/outlining.md) och [import av 4klang-data till nodgrafer](docs/4klang.md).

## Återbygg en exporterad ASM med skript

För att jämföra **genereringstid** och spara den snabbaste ljudverifierade varianten finns [mätverktyget render_time](docs/render-time.md). F6 behåller sitt vanliga storleksval.

Kör kommandona från repots rot i PowerShell 7 på Windows. Båda byggsätten kräver NASM i `PATH` och Windows SDK med x86-bibliotek. Spara först en export med F6 som `song.asm` i repots rot.

### Packad EXE med Crinkler

| Verktyg | Installation |
| --- | --- |
| [Crinkler 3.0b](https://github.com/runestubbe/Crinkler/releases) | Ladda ner och packa upp manuellt. Ange sökvägen till Win64-versionen av `Crinkler.exe` med `-Crinkler`. |

NASM och Crinkler körs direkt i PowerShell 7. Bygget fungerar offline. Windows SDK behöver innehålla `kernel32.lib`, `user32.lib` och `winmm.lib` för x86.

```powershell
$crinkler = 'C:\tools\crinkler30b\Win64\Crinkler.exe'
./tools/build-song.ps1 -Asm ./song.asm -Crinkler $crinkler
```

### Vanlig EXE utan packning

Det här byggsättet använder Rusts `rust-lld.exe`. Installera Rust för Windows med `rustc` i `PATH`. Crinkler behövs inte.

```powershell
./tools/build-song.ps1 -Asm ./song.asm
```

Båda kommandona skriver `song.exe` bredvid ASM-filen och ersätter en eventuell tidigare EXE med samma namn. Läs [exportguiden](demos/README.md) för att bygga direkt från en låtfil och jämföra packade varianter med `pack-song.ps1`.

## Mer om Synthen

- [DSP-språket](docs/dsp.md)
- [Project DSP – egna funktioner och delat minne](docs/project-dsp.md)
- [Projektets specifikation](SPEC.md)
