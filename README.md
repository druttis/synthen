# Synthen

Synthen är en tracker med en modulär synth. [Hämta Early Access för Windows x64](https://github.com/druttis/synthen/releases/tag/v0.1.0-early-access.2), packa upp ZIP-filen och starta `Synthen.exe`. Öppna `demos/songs/song.json` och tryck på mellanslag för att spela eller stoppa låten.

## Maskinkod i editorn

På Windows x64 kompilerar den senaste källkoden DSP i bakgrunden. Du kan ändra reglage medan toner och effekter fortsätter klinga. [Körning och mätning](docs/native-dsp.md) beskriver hur du jämför med referens-VM.

## Trackern

I [Switchyard](demos/songs/Switchyard.json) spelar trummor och bas i 172 BPM. Till vänster ser du låtens fyra patterns. I mitten redigerar du noter och anslagsstyrka för varje spår. [Lyssna på Switchyard](demos/audio/Switchyard.mp3) eller [utforska fler demolåtar](demos/Three-Tracks.md).

![Switchyard i trackern med basnoten D-2 markerad i spåret Tunnel](docs/screenshots/tracker.png)

## Global för hela låten

I den senaste källkoden kan en oscillator styra flera spår och effekter samtidigt. Öppna [Shared Motion](demos/songs/Shared-Motion.json) och välj **F4 → Global → Edit**. Ändra Hz för att höra hur båda strängarna följer samma puls. [DSP-guiden](docs/dsp.md) visar hur Global Output och Global Input kopplas ihop.

## Patchdesignern

I den senaste källkoden finns [en fabriksbank med nio patchar och två nya låtar](demos/factory/README.md). Öppna **Library** och välj **Factory Categories** för att bläddra bland noderna. De nya noderna kräver en nyare version än Early Access 2.

Tryck **F2** för att redigera det valda spårets instrument. I exemplet styr en ADSR hur starkt oscillatorns sågtandsvåg hörs. Signalen går sedan genom ett lågpassfilter till utgången. Tryck **F5** för att lyssna på låten medan du ändrar ljudet.

![En oscillator och en ADSR kopplade till Mul, följt av ett SVF-filter och Mono Out](docs/screenshots/patch.png)

## Export

[Se ljudjämförelser och packade filstorlekar](docs/library-verification.md) för de medföljande låtarna och läs hur du upprepar mätningarna.

**Du behöver varken AGM eller Crinkler för att använda editorn eller exportera med F6.** F6 sparar låten och spelarkoden som 32-bitars NASM-källkod. För att bygga en fristående `song.exe` med ljuduppspelning behöver du även byggskripten i [tools](tools), som ingår i källkoden.

## Krav för att bygga song.exe

Kör kommandona från repots rot i PowerShell 7 på Windows. Båda byggsätten kräver NASM i `PATH` och Windows SDK med x86-bibliotek. Spara först en export med F6 som `song.asm` i repots rot.

### Packad EXE med AGM och Crinkler

| Verktyg | Installation |
| --- | --- |
| [Crinkler 3.0b](https://github.com/runestubbe/Crinkler/releases) | Ladda ner och packa upp manuellt. Ange sökvägen till Win64-versionen av `Crinkler.exe` med `-Crinkler`. |
| JDK 25 | Installera manuellt. Sätt `JAVA_HOME` till JDK-katalogen eller lägg `java` i `PATH`. |
| [AGM 1.0.2](https://github.com/druttis/agm/releases/tag/v1.0.2) | `tools/agm.ps1` hämtar automatiskt arkivet vid första körningen, verifierar SHA-256 och packar upp det lokalt i `target/tools`. |

För offlinebyggen kan du i förväg lägga `agm-1.0.2.zip` i `target/tools`. Windows SDK behöver innehålla `kernel32.lib`, `user32.lib` och `winmm.lib` för x86.

```powershell
$crinkler = 'C:\tools\crinkler30b\Win64\Crinkler.exe'
./tools/build-song.ps1 -Asm ./song.asm -Crinkler $crinkler
```

### Vanlig EXE utan packning

Det här byggsättet använder Rusts `rust-lld.exe`. Installera Rust för Windows med `rustc` i `PATH`. Java, AGM och Crinkler behövs inte.

```powershell
./tools/build-song.ps1 -Asm ./song.asm
```

Båda kommandona skriver `song.exe` bredvid ASM-filen och ersätter en eventuell tidigare EXE med samma namn. Läs [exportguiden](demos/README.md) för att bygga direkt från en låtfil och jämföra packade varianter med `pack-song.ps1`.

## Mer om Synthen

- [DSP-språket](docs/dsp.md)
- [Project DSP – egna funktioner och delat minne](docs/project-dsp.md)
- [Projektets specifikation](SPEC.md)
