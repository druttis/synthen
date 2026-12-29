# Avrundning i DSP och Win32

`round(x)` ger en int. Halvtal avrundas till närmaste jämna heltal. Exempelvis ger både 1,5 och 2,5 resultatet 2. Ett heltal behålls exakt, även när det saknar exakt Float32-representation. För NaN, oändligheter och avrundade värden utanför i32 används −2³¹. Se [DSP-hjälpen](dsp.md) för skillnaden mot `int`, `floor` och `ceil`.

## När används FIST?

Med 2,5 på stacktoppen skriver både FIST och FISTP heltalet 2 vid normal avrundning. FIST lämnar 2,5 på stacken. FISTP tar bort värdet. Ingen av dem lämnar heltalet 2 på stacken.

| Användning | Genererad kod |
|---|---|
| Sista användningen går direkt till en heltalsvariabel | FISTP till destinationen |
| En kopia av ST0 avrundas till en heltalsvariabel medan originalet ska behållas | FIST till destinationen utan föregående kopiering |
| Heltalsarray med kontrollerat index | FIST vid giltigt index, gemensam pop även vid miss |
| Det avrundade heltalet behövs i ett fortsatt uttryck | FISTP och FILD via temporärminne |

Direkt lagring kräver en säker instruktionsföljd utan mellanliggande hoppmål. `ceil(x)` använder `-floor(-x)` i x87-exporten. Floor-rutinen återställer avrundningsläget innan nästa operation.

## Fluxerator utan Crinkler

Vid ny import ersätter `offset = round(shift);` den tidigare trunkeringen med ett separat villkor för bråkdel och paritet. Den gamla låtfilen är oförändrad. De 25 DLL-instanserna delar fortfarande en rutin. I den nya rutinen förbrukas shift vid tilldelningen, så exportören använder FISTP.

| Relativ CALL, frekvensordnad stack-compact | Instruktioner | Kod | Data | Totalt | DLL-kod |
|---|---:|---:|---:|---:|---:|
| [§61](kompakt-x87-61.md) | 1 230 | 3 465 | 4 006 | 7 471 | 749 |
| Ny import | 1 142 | 3 231 | 4 006 | **7 237** | 583 |

DLL minskar med 166 byte. När sista anropet till vm_to_int försvinner sparas ytterligare 61 byte för hjälprutinen och 7 byte genom kortare hopp i vm_exp2. En låt som fortfarande använder dynamisk `int(x)` kan behöva behålla hjälprutinen.

### Reproduktion

Importera med `python tools/import_4klang.py 4klang.inc NY.json --labels-from TIDIGARE.json` och exportera med `synthen --export-variants NY.json DIR --byte-pool --opcode-orders`. Använd en ny utfil. Jämför `stack-compact-relative-frequency.asm` enligt [§60](instruktioner-60.md). Full stereo med `tests/support/render.asm` gav samma 47 747 368 PCM-byte som §61. Ingen manuell lyssning gjordes.

På Windows med NASM, rust-lld och x86-biblioteken i Windows SDK körs `cargo test --release --test rounding -- --include-ignored`. Sätt SYNTHEN_TEST_EXE till det nybyggda programmet och kör `python -B -m unittest tools.test_import_4klang` för importproven.
