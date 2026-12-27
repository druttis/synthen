# Demolåtar

## Shared Motion

[Shared Motion](songs/Shared-Motion.json) använder Soundboards två strängar.
En gemensam oscillator styr båda spårens nivå. Öppna F4 → Global och ändra Hz
i Shared motion för att höra hur båda följer samma puls.

## Soundboard

[Lyssna på de tre versionerna (MP3)](audio/Soundboard.mp3). Samma fem sekunder spelas tre gånger med en halv sekunds paus. Alla tre går genom kroppens filter och har samma nivåhöjning på 15 dB i ljudexemplet.

| Start | Vad du hör |
|---|---|
| 0 s | Bara anslagen, med båda returkabelingångarna frånkopplade. |
| 5,5 s | Last Voice sluter fördröjningsslingan så att varje sträng klingar. |
| 11 s | Last FX kopplar också tillbaka resonanskroppen till båda strängarna. |

Öppna [Soundboard](songs/Soundboard.json) med **Open Song** i ett aktuellt bygge och spela med **F5**. Två strängar delar en resonanskropp. Stoppa, tryck **F4** och ändra **LAST** från **FX 01** till **OFF** för att höra skillnaden utan retur. Låt **SEND** stå kvar på **FX 01** så att kroppen fortfarande hörs.

Du kan även öppna [Resonant String](Resonant-String.json) som instrument och [Wood Body](Wood-Body.json) som FX-patch. Koppla dem i routingvyn enligt ovan. Läs om [återkoppling och stämning](../docs/dsp.md#återkoppling).

Prova [Relay Room och Glass Harbor](factory/README.md) med sju instrument och två stereoeffekter från fabriksbanken. Använd ett aktuellt bygge av Synthen.

I versionen med Voice/Global kan du öppna [Shared Pulse](Shared-Pulse.json) med **Open** i patchvyn och [prova gemensam pulsbreddsmodulation](../docs/dsp.md#voice-och-global).

Utforska [tre låtar och fyra DSP-noder](Three-Tracks.md) eller prova [14 instrumentpatchar](patches/README.md). Du kan också lyssna på [ljudexemplen](audio/) utan att starta Synthen.

Öppna [songs/song.json](songs/song.json) med **Open Song** i trackern. Tryck F5 för att spela eller stoppa. F2 växlar mellan tracker och patch. F4 visar FX-routing. Du kan öppna Edit på en FX-lane och ändra reglage medan låten fortsätter.

## Exportera låt och x87-spelare

Tryck **F6** i trackern eller routingvyn. **Snabb ASM** är förvalt. Välj målfil och tryck Enter för att exportera en kopia av projektet med osparade ändringar. Pågående uppspelning kan fortsätta under exporten.

### Inbyggd packning

Välj **Minsta ASM** för källkod eller **Minsta EXE + ASM** för ett sammanhörande par. Båda använder NASM och Crinkler direkt och behöver x86-versionerna av kernel32.lib, winmm.lib och user32.lib i Windows SDK. NASM ska finnas i PATH. Om alternativen är grå, kontrollera feltexten, välj Crinkler.exe med **Bläddra** och tryck **Kontrollera igen**. Editorn sparar sökvägen i `%APPDATA%/Synthen/crinkler.txt`. Kommandoraden använder `--crinkler` eller PATH.

```powershell
$app = './target/release/synthen.exe'
$cr = 'C:\tools\crinkler30b\Win64\Crinkler.exe'
& $app --pack-asm demos/songs/song.json target/small.asm --crinkler $cr --extended
& $app --pack-exe demos/songs/song.json target/song.exe --crinkler $cr --size-budget 100 --optimize-calls --outline
```

- **Inlining** (`--optimize-calls`) provar att ersätta anrop med rutinens kod. **Outlining** (`--outline`) letar efter block som kan delas. Sökningen är inte uttömmande.
- **Extraförsök** (`--size-budget`) begränsar ytterligare varianter till 0–1000 efter grundsökningen. Standardvärdet 0 behåller grundsökningen. Synthen kan prova ändringar på både den ursprungliga och den inlinade koden.
- **Utökad x87** (`--extended`) ändrar precisionen. Ljudet jämförs alltid med en referens i samma precision.
- Följ aktuellt steg, tidsåtgång, antal byggen och minsta verifierade storlek i dialogen. Escape avbryter. Jobbet startar aldrig den färdiga musikspelaren.

Synthen packar först alla valda försök med Crinkler INSTANT, inklusive kombinationer av inlining och extraförsök inom budgeten. Därefter renderas referensen en gång. Synthen provar mindre EXE-filer i stigande storleksordning och stannar vid första bitidentiska PCM-ström. Om ingen klarar kontrollen behålls referensen. `--verify-all` är ett mätläge för CLI som efter packningen renderar varje unikt bygge. [Mätprotokoll](../docs/native-packing.md).

Kör följande från repots rot för att exportera den medföljande demon och assemblera den med NASM.

```powershell
cargo run --release -- --export-demo target/song.asm
nasm -f win32 -Werror target/song.asm -o target/song.obj
```

### Packa song.exe med Crinkler

Ange sökvägen till en separat installation av Crinkler 3.0b. Använd den ursprungliga ASM-exporten med SAMPLE_RATE och SONG_SAMPLES kvar.

```powershell
./tools/build-song.ps1 target/song.asm -Crinkler 'C:\tools\crinkler30b\Win64\Crinkler.exe'
```

PowerShell 7 kör NASM och länkar direkt med Crinkler i INSTANT-läge. Ett lyckat bygge ersätter song.exe utan att starta spelaren. Utelämna `-Crinkler` för vanlig länkning. Testa med `./tests/song-exe.ps1 -Crinkler $crinkler` där $crinkler är sökvägen till Crinkler.exe.

Ange en egen sparad låt med `--export-asm`. F6 och vanlig export avrundar mellanresultat till float32. Lägg till `--extended` sist efter argumenten till `--export-asm`, `--export-demo` eller `--export-variants` för att låta temporära värden ligga kvar i x87 med högre precision. Motsvarande val i `tools/pack-song.ps1` är `-ExtendedPrecision`. Det kan minska filen men också ändra ljudet, särskilt vid fasberäkningar och återkoppling. Jämför med standardexporten innan du väljer version.

```powershell
cargo run --release -- --export-asm demos/songs/song.json target/song.asm
```

Länka `song.obj` med ett 32-bitars Windows-program. NASM-filen innehåller både låtdata och spelaren. Använd värdet för `SONG_SAMPLES` från ASM-filen som antal stereoramar.

```c
extern void __cdecl synthen_render(float *stereo);
static float stereo[SONG_SAMPLES * 2];

void prepare_song(void) {
    synthen_render(stereo);
}
```

Varje anrop renderar hela låten från början. Anropa seriellt före uppspelning. Bufferten innehåller vänster och höger kanal växelvis som 32-bitars float vid `SAMPLE_RATE`. Värdprogrammet skickar ljudet till ljudkortet.

Kör de nativa testerna på Windows med NASM i PATH, rust-lld och Windows SDK:s x86-bibliotek installerade.

```powershell
cargo test --release --locked --test win32_player -- --ignored
cargo test --release --locked --bin synthen demo_matches_native_player -- --ignored --nocapture
```

### Välj den minsta packade spelaren

Med PowerShell 7, NASM och Crinkler enligt ovan kan du jämföra fyra exportstrategier och en alternativ minneslayout. Bygg först Synthen från repots rot.

```powershell
cargo build --release
./tools/pack-song.ps1 -Song demos/songs/song.json -Output target/song.exe -Crinkler 'C:\tools\crinkler30b\Win64\Crinkler.exe'
```

Skriptet visar storleken på varje packad spelare och sparar den minsta som `target/song.exe`. Motsvarande NASM-källa från Synthen sparas som `target/song.asm`. Dessa filer ersätts först när alla byggen har lyckats. Ingen spelare startas.

Alla varianter behåller en opcode per nodtyp även när olika inställningar kräver interna kodvägar. Vid lika storlek prioriteras **specialized**, sedan **shared**, **hybrid**, **compact** och sist **compact-original**. Compact kan läsa Global-signaler direkt, ersätta konstanta signaler med fasta värden och utelämna överflödiga x87-lagringar och oanvänd initialisering. För kompatibla nodtyper utan parametrar kan shared även dela opcode mellan typer och hybrid dela delrutiner. F6 och `--export-asm` använder fortfarande specialized. Kör `./target/release/synthen.exe --export-variants demos/songs/song.json target/variants` för att granska källfilerna i en ny eller tom katalog.

När compact ändras av tidig konstantvikning eller borttagna röstplatser får du också `compact-original.asm`. Den behåller den tidigare minneslayouten eftersom en mindre röstbuffert ibland kan ge en större packad fil. Använd en ny eller tom katalog för varje export.

### Normaliserade konstanter

För en större sökning kan du kombinera `-OptimizeCalls -Outline -SizeBudget 100`. Budgeten är ett tak för extra varianter efter den ordinarie sökningen. Antalet beror på vilka omvandlingar som är möjliga på vinnande ASM. Inlining använder förbehandlad NASM som saknar viss metadata. För att även mäta alternativ som behöver den ursprungliga strukturen, kör en separat packning med `-SizeBudget 100` utan `-OptimizeCalls` och ange ett annat filnamn. Se [mätningarna](../tools/size20/README.md).

Packaren provar automatiskt även `--byte-pool`. Exakta signerade n/128-värden delas med normaliseringsloopen vid låtstart. Varianten `-byte` behåller EBX-basen i .data och `-bss-byte` flyttar den till .bss. Båda jämförs med hela originalfilen efter Crinkler. Vid lika storlek behålls originalet.

### Dela återkommande DSP-kod

Lägg till `-Outline` i packningskommandot för att även prova delrutiner för upprepade x87-instruktioner. Använd `-Outline -OptimizeCalls` för att kombinera med inlining. Det ökar antalet byggen. Se [mätningar och begränsningar](../docs/outlining.md).

### Jämför inlining efter packning

Lägg till `-OptimizeCalls` för en långsammare sökning. Skriptet kör NASM:s förprocessor så att bara anrop som faktiskt byggs räknas. Varje intern rutin provas för sig mot samma bas. Exempelvis kan en delad slumprutin spara plats när flera noder använder den.

```powershell
./tools/pack-song.ps1 -Song demos/songs/Shared-Motion.json -Output target/motion.exe -Crinkler 'C:\tools\crinkler30b\Win64\Crinkler.exe' -OptimizeCalls
```

Skriptet jämför alla skilda baser och provar sedan att kombinera förbättringarna i storleksordning. Det redovisar varje uppmätt storlek och varför ett anrop eventuellt hoppas över. Sökningen är inte uttömmande. Den kan missa kombinationer som bara vinner när flera rutiner ändras samtidigt. Vid vinst sparas den förbehandlade ASM-källan tillsammans med programmet. Värdens externa Windows-anrop ingår inte i sökningen.

[Se mätningen av EXE-storlek och ljud](../docs/export-optimization.md).

### En röst per spår

Klicka på **VOICE MGMT ON** under låtsekvensen när uppspelningen är stoppad. I läget **OFF** återanvänder varje spår en enda röst. Nästa ton triggar om den direkt och kan kapa en pågående utklingning. En OFF-rad släpper tonen som vanligt. Valet sparas i låten och används även vid export. Tangentbord och MIDI behåller sin polyfoni vid separat provspelning.

## Läs den genererade spelaren

Sök efter `patches_data:` i ASM-filen. Följ nodens alias, till exempel `OP_OSC`, via `%define` till dess opcode. Motsvarande plats i `node_table` ger rutinen. I shared kan flera specialiseringar gå via samma tabellplats. De efterföljande operandbyten innehåller värden och bindningar som skiljer instanserna åt. Gemensamma värden finns direkt i rutinen eller i dess konstanttabell. Kompilatorn tilldelar numren på nytt vid varje export. För opcode 255 och högre används prefixet `db 255` följt av ett 32-bitars nummer.

Kommentaren `stack links` anger hur många kablar som överför sitt värde direkt på x87-stacken. Samma nodrutin kan skicka en instans direkt till nästa beräkning och spara en annan instans i röstminnet. När båda behövs anger destinationsordet 256 direkt överföring och 0–255 en minnesplats. `OP_ACTIVE` läser valda aktivitetsutgångar och `OP_END` avslutar patchen.

## Bygg en fristående song.exe

Exportera först med F6 eller CLI. Använd PowerShell 7 på Windows med NASM i PATH, Rusts rust-lld och Windows SDK:s x86-bibliotek installerade.

```powershell
./tools/build-song.ps1 target/song.asm
./target/song.exe
```

Bygget skapar eller ersätter exe-filen med samma basnamn bredvid ASM-filen. Använd betrodd NASM-kod. Skriptet läser in den med NASM:s `-p` och länkar [uppspelningskoden](../tools/play.asm) mot Kernel32 och WinMM. ASM-filen ändras inte.

Distribuera enbart exe-filen. Den renderar låten i minnet, spelar ett varv via Windows standardenhet och avslutas automatiskt. Ingen konsol visas. Vid ljudfel returnerar den en felkod.

Efter `cargo build --release` kontrollerar `./tests/song-exe.ps1` bygget. Lägg till `-Play` för att även spela demolåten utan ASM-filen och mäta speltiden.
