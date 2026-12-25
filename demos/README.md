# Demolåtar

Öppna [songs/song.json](songs/song.json) med **Open Song** i trackern. Tryck F5 för att spela eller stoppa. F2 växlar mellan tracker och patch. F4 visar FX-routing. Du kan öppna Edit på en FX-lane och ändra reglage medan låten fortsätter.

## Exportera NASM-data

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

ASM-filen innehåller låtdata, bytekod och reserverat minne. För att spela Win32-objektet behövs en interpreter som är planerad till nästa steg. För att höra låten nu använder du trackern.
