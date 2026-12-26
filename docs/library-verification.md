# Verifiering av syntbiblioteket

Mätning den 26 december 2026 på Synthen `087bbfe` med utökade regressionstester. Windows x64, Rust 1.100.1, NASM 3.02, JDK 25.0.2, AGM 1.0.2 och Crinkler 3.0b. Inga ändringar av ljudmotorn ingår i denna verifiering.

## Kompatibilitet

Den medföljande [ursprungliga låten](../demos/songs/song.json) exporterades med både Early Access 2 (`6929b6b`) och den aktuella spelaren. Båda Win32-renderingarna gav **exakt samma 737 280 stereoramar** trots att assemblerkoden skiljer sig. SHA-256 för råa, sammanflätade vänster- och högersample i float32 med lägsta byte först var `24a0b182a0e8834b66d1ed88894813d5bbd2d90858ebc23ad29f3b64d1e1ad71`.

- De 14 äldre instrumenten i [demos/patches](../demos/patches) laddades, sparades och öppnades på nytt. En ton med uppsläpp jämfördes i VM, redigerbar stack och specialiserad stack.
- En äldre LFO styrde både fas och frekvens på en äldre Osc. Testet kontrollerade kablar, reglage och två hela LFO-perioder mot beräknade värden för sinus och sågtand.
- En nekad kabel från Voice till Global lämnade en pågående ton i fas med en ostörd referens.
- En impuls på sista vänstersamplet i ett ljudblock nådde nästa block utan läckage till höger. Testet kördes med 16 röster för Last Voice, Last Track och Last FX samt med båda körordningarna för två FX-lanes.

## Ljud i Rust och Win32

Varje låt renderades från början till slut. Tabellen visar största absoluta samplevärde i någon av motorerna och RMS-felet mellan Rusts stackspelare och Win32 över båda kanalerna. Gränsen för RMS-fel är 0,001. Alla värden var ändliga. Testet i [export.rs](../src/designer/tracker/export.rs) använder [render.asm](../tests/support/render.asm) som även kontrollerar upprepad rendering och buffertgränser.

| Låt | Stereoramar | Topp | RMS-fel |
|---|---:|---:|---:|
| song.json | 737 280 | 0,711330 | 3,6 × 10⁻⁹ |
| Side Street | 1 486 451 | 0,389532 | 3 × 10⁻¹⁰ |
| Switchyard | 1 071 627 | 0,420948 | 9 × 10⁻¹⁰ |
| Pale Orbit | 2 425 263 | 0,331193 | 7 × 10⁻¹⁰ |
| Relay Room | 847 058 | 0,426795 | 3,9 × 10⁻⁹ |
| Glass Harbor | 1 404 878 | 0,345157 | 5,5 × 10⁻⁹ |
| Soundboard | 240 000 | 0,126887 | 0 |

## Packad storlek

Varje rad avser en komplett fristående Win32-EXE inklusive WinMM-uppspelning. Samma specialiserade export och standardprecision användes genomgående. Skillnaderna gäller de här arrangemangen. Koddelning och komprimering gör att de kan bli andra i en annan låt.

| Underlag | Variant | Byte | Ökning |
|---|---|---:|---:|
| song.json | Ursprunglig låt | 2 210 | |
| Shared Pulse i första instrumentplatsen | Voice | 1 992 | |
| Shared Pulse i första instrumentplatsen | Global | 2 057 | 65 |
| Soundboard | Bara anslag | 1 911 | |
| Soundboard | Med Last Voice | 2 015 | 104 |
| Soundboard | Även Last FX | 2 068 | 53 |
| Relay Room | Båda FX-lanes utan patch | 3 153 | |
| Relay Room | Wide Tape och Peak Guard | 3 665 | 512 |

Två körningar gav identiska storlekar och samma SHA-256 för respektive assemblerfil. För Relay Room återstår 431 byte till 4 096 i den fristående filen. Ett helt intro måste även rymma grafik och övrig kod. Ljudjämförelserna gjordes på Win32-renderaren före packning. De packade filerna mättes på disk. Ingen manuell provlyssning ingick.

## Upprepa mätningen

Kör från projektets rot med Windows SDK för x86 och NASM i sökvägen. Använd PowerShell 7 för packningen och ange sökvägen till Crinkler. JDK måste finnas i sökvägen eller via `JAVA_HOME`.

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked --no-fail-fast -- --include-ignored --nocapture
./tools/measure-library.ps1 -Crinkler C:\verktyg\Crinkler.exe
```

[Mätskriptet](../tools/measure-library.ps1) bygger releaseversionen, skapar tillfälliga kopior av låtarna och skriver assemblerkod, EXE, loggar och `sizes.csv` i en egen katalog under `target`. För jämförelsen med Early Access 2 körs även den äldre versionens `--export-asm demos/songs/song.json` med en separat utfil. Använd samma [Win32-testvärd](../tests/support/win32.rs) för båda exporterna och jämför råljudet före eventuell nivåjustering eller ljudkodning.
