# Demolåtar

Öppna [songs/song.json](songs/song.json) med **Open Song** i trackern. Tryck F5 för att spela eller stoppa. F2 växlar mellan tracker och patch. F4 visar FX-routing. Du kan öppna Edit på en FX-lane och ändra reglage medan låten fortsätter.

## Exportera låt och x87-spelare

Tryck F6 i trackern för att exportera den aktuella låten. Exporten använder en kopia av projektet när du väljer fil. Du kan fortsätta spela och redigera medan rösterna analyseras.

Kör följande från repots rot för att exportera den medföljande demon och assemblera den med NASM.

```powershell
cargo run --release -- --export-demo target/song.asm
nasm -f win32 -Werror target/song.asm -o target/song.obj
```

Ange en egen sparad låt med `--export-asm`.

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

## Läs den genererade spelaren

Sök efter `patches_data:` i ASM-filen. Varje `db OP_NODE_N` anropar rutinen `node_N:` via `node_table`. De efterföljande operandbyten innehåller värden och bindningar som skiljer instanserna åt. Gemensamma värden finns direkt i rutinen eller i dess konstanttabell. Kompilatorn tilldelar numren på nytt vid varje export. För opcode 255 och högre används prefixet `db 255` följt av ett 32-bitars nummer.

Kommentaren `stack links` anger hur många kablar som överför sitt värde direkt på x87-stacken. Samma nodrutin kan skicka en instans direkt till nästa beräkning och spara en annan instans i röstminnet. När båda behövs anger destinationsordet 256 direkt överföring och 0–255 en minnesplats. `OP_ACTIVE` läser valda aktivitetsutgångar och `OP_END` avslutar patchen.
