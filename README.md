# Synthen

Synthen är en tracker med en modulär synth. [Hämta Early Access för Windows x64](https://github.com/druttis/synthen/releases/tag/v0.1.0-early-access.2), packa upp ZIP-filen och starta `Synthen.exe`. Öppna en låt med **Open Song** och tryck på F5 för att spela eller stoppa.

## Maskinkod i editorn

På Windows x64 kompilerar den senaste källkoden DSP i bakgrunden. Du kan ändra reglage medan toner och effekter fortsätter klinga. [Körning och mätning](docs/native-dsp.md) beskriver hur du jämför med referens-VM.

## Trackern

Till vänster ser du låtens patterns. I mitten redigerar du noter och anslagsstyrka för varje spår.

![Switchyard i trackern med basnoten D-2 markerad i spåret Tunnel](docs/screenshots/tracker.png)

## Gemensam DSP för hela låten

Med `pre_sample()` kan flera spår och effekter läsa samma värde från projektminnet. Se [DSP-guiden](docs/dsp.md).

## Verktygsraden

På **Tracker** finns **New Song**, **Open Song**, **Save Song** och **Export**. En ny låt börjar med ett spår och en spelbar patch. **Play/Stop** (F5) fortsätter att fungera när du byter flik. Välj **Tracker** för att redigera noter, **Instrument** för det valda spårets patch, **FX** för låtens gemensamma effektgraf, **DSP** för projektets kod och **SETTINGS** för låtens inställningar. I patchvyn finns separata knappar för att öppna och spara en enskild patch.

I **SETTINGS** väljer du Voice Management och Sample Rate när låten är stoppad. Inställningarna sparas i låten. Förhandslyssning, JIT, FX och export använder samma frekvens. Synthen visar vilka frekvenser Windows rapporterar för den delade ljudströmmen. Du kan också köra `synthen --devices`. Synthen omsamplar inte och ändrar inte Windows standardformat.

Om en låt har en frekvens som utgången saknar får du välja om låten ska öppnas med enhetens standardfrekvens. Ett nej avbryter öppningen. Filen ändras först när du sparar. Utan ljudenhet kan du redigera och exportera med låtens sparade frekvens.

En ny låt skickar spåren till **Stereo In** som är direktkopplad till **Audio Output**. Första **Stereo In** är alltid standardingången. Lägg till **Mono In** eller ytterligare en **Stereo In** i FX och välj sedan ingång i spårrubrikens meny i Tracker. Flera spår kan dela ingång. Stoppa uppspelningen innan du ändrar destination eller lägger till och tar bort ingångar. Äldre låtar med extra FX-lanes går inte att öppna.


## Patchdesignern

Välj **Instrument** och sök i nodbiblioteket till vänster eller välj en kategori. Dra en nod till grafen. Klicka på stjärnan för att spara en favorit och högerklicka för att ändra bild eller taggar. Med **mellanslag** kan du också söka direkt vid pekaren. De nya noderna kräver en nyare version än Early Access 2.

Välj **Instrument** eller tryck **F2** för att redigera det valda spårets instrument. Dubbelklicka på flera noder för att [visa reglagen sida vid sida](docs/screenshots/node-dialog.png). Dra i rubriken för att flytta ett fönster och dubbelklicka där för att minimera eller återställa det. Klicka i grafen för att fortsätta koppla noder. **F5** startar och stoppar låten även med öppna fönster. Instrument och FX har var sin fönsterplacering under sessionen.

Dra en ratt uppåt eller nedåt och håll **Shift** för finjustering. Dubbelklicka på ett reglage för att återställa standardvärdet. Två val visas som en omkopplare. Längre listor får knappar om alla ryms, annars en stegad ratt. Klicka på namnet i rubriken och tryck **Enter** för att döpa om typen i hela projektet. **Esc** avbryter namnredigeringen eller stänger det översta fönstret. **Shift+Esc** stänger alla i aktuell patch. Ändrade värden finns kvar.

Prova [Delay i FX](docs/screenshots/delay-presets.png). Välj **Echo**, **Chorus**, **Flanger** eller **Reverb** och justera sedan rattarna. Du kan söka på presetnamn i biblioteket och [deklarera egna presets](docs/dsp.md#presets) i vilken nod som helst.

Skriv `group "Generator";` i [nodens DSP-kod](docs/dsp.md) för att visa nodtypen i en sökbar grupp i biblioteket.

**Edit DSP** ändrar alla instanser av typen, även i andra instrument och effekter. Varje instans har egna reglage och kablar. Välj **Make Unique** före redigering om du bara vill ändra den valda noden. Sidfoten visar hur många instanser som berörs. **Shared code** räknar andra typer som har samma DSP men redigeras separat. Läs mer om [delade typer](docs/dsp.md#delade-nodtyper).

**Nodfärgerna visar signalflödet.** Gröna noder har bara utgångar, gula har både ingångar och utgångar, röda har bara ingångar och blå saknar båda. Ljud och modulation använder samma runda signalportar. Styr modulationsdjupet med en separat förstärkningsnod. Kablarna följer färgen på noden de kommer från.

![Kompakta noder i instrumentvyn med Osc och ADSR kopplade till Mul och vidare till Mono Out](docs/screenshots/patch.png)

## Export

[Se ljudjämförelser och packade filstorlekar](docs/library-verification.md) för de medföljande låtarna och läs hur du upprepar mätningarna.

Öppna exportdialogen med **F6**. Enter ger **Snabb ASM** utan externa verktyg. Välj precision för alla tre exportformaten.

- **Strict** är förvalt och behåller Float32-avrundningarna.
- **Compact** använder x87-mellanvärden i skriptad DSP. Ljudet kan skilja sig från Strict. Storleksvinsten beror på låten. Se [mätningar av exportprecision](docs/export-precision-85.md).

Minsta ASM och Minsta EXE kräver bitidentiskt ljud mot Snabb ASM med vald precision. Valet påverkar inte uppspelningen i editorn. Lägg till `--compact` efter målfilen vid `--export-asm`, `--pack-asm` eller `--pack-exe`, exempelvis `synthen --export-asm song.json song.asm --compact`.

- **Minsta ASM** sparar källkoden till den minsta verifierade spelaren.
- **Minsta EXE + ASM** sparar både Win32-spelaren och dess källkod.

Båda storlekslägena mäter den packade EXE-filen. De kräver NASM i `PATH`, Windows SDK med x86-bibliotek och [Crinkler 3.0b](https://github.com/runestubbe/Crinkler/releases). Välj `Crinkler.exe` med **Bläddra** eller lägg programmet i `PATH`. Dialogen visar vad som saknas. Inga skript behövs för den inbyggda packningen.

Med `synthen --export-vm song.json vm.asm` kan du välja [stack-VM med DEC-dispatch](docs/dec-82.md) direkt. Exporten använder en gemensam instruktionsström för `CODE_` och `VMOP_`, med separata operander när formatet tillåter det. Den använder Float32 och kräver ingen länkare. Snabb ASM, `--export-asm` och `--export-demo` använder samma tabellfria spelare. Båda storlekslägena väljer enbart tabellfria CALL/RET-varianter.

Byt ut `song.json` mot din egen låtfil i kommandot nedan.

```powershell
./target/release/synthen.exe --pack-exe song.json target/song.exe --crinkler 'C:\tools\crinkler30b\Win64\Crinkler.exe' --size-budget 100 --optimize-calls --outline
```

Storlekslägena jämför automatiskt [direktkod och DSP-bytekod](docs/compact-dsp.md). Outlining kan även dela DSP-block med flera olika operander. Se [delning av DSP-kod](docs/outlining.md) och [import av 4klang-data till nodgrafer](docs/4klang.md).

Både F6 och CLI provar [COFF-sektioner och Crinkler-inställningar](docs/crinkler-46.md) samt [omnumrerade opkoder och kompaktare DSP-rutiner](docs/dsp-47.md) vid storleksoptimering, även med `--size-budget 0`. Det tar längre tid och en mindre EXE kan kräva mer virtuellt minne. Rapporten visar `SizeOfImage` i byte. Behåll kommentarerna `synthen-link` och `synthen-host` i exporterad ASM för att återbygga med samma inställningar.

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

Båda kommandona skriver `song.exe` bredvid ASM-filen och ersätter en eventuell tidigare EXE med samma namn.

## Mer om Synthen

- [DSP-språket](docs/dsp.md)
- [Project DSP – egna funktioner och delat minne](docs/project-dsp.md)
- [Projektets specifikation](SPEC.md)

### Historiska tester

Demomaterialet ingår inte längre. Vanliga tester körs med `cargo test`. För historiska jämförelser med `--include-ignored` och mätskripten anger du sökvägen till den tidigare demokatalogen i `SYNTHEN_DEMO_DIR`.

```powershell
$env:SYNTHEN_DEMO_DIR = 'C:\musik\demos'
```
