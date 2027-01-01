# Variabla loopgränser i DSP

I [DSP-hjälpen](dsp.md) finns ett exempel med baklänges kopiering och
ett reglage som anger antalet samples. Samma syntax används vid ny
4klang-import. En DLL-instans med en eller åtta tappar använder nu
`for k in 0..count`. Tidigare låg `if k < count` inuti `for k in 0..8`.

## Kodgenerering

Kompilatorn sparar föränderliga uttryck i källordning. Parametrar och
yttre räknare är oföränderliga under loopen och kan läsas direkt.
Ett fast intervall får ett exakt antal varv. För ett dynamiskt intervall
sätter kompilatorn en övre gräns utifrån start, slut och steg, som mest
4096 varv per inträde. Samma gräns används i arbetsbudgeten.

Ett falskt loopvillkor går direkt förbi den innersta loopens bakåthopp.
När alla anrop har positiva korta gränser kan exportern i stället testa
räknaren vid bakåthoppet enligt [§121](buffer-bounds-121.md). Även en
instans med noll som möjlig gräns behöver kunna hoppa över hela kroppen.

## Win32-mätning

Två körningar med samma lokala Fluxerator-shared.json, 44 100 Hz och OFF 255.
Den andra körningen använde en kopia med enbart den nya DLL-loopen.
En ny import av samma lokala 4klang-underlag gav samma vanliga ASM-export
som kopian. Projektfilen på disk ändrades inte.

| Byte | §121 | Oförändrad låt | Direkt gräns |
|---|---:|---:|---:|
| Maskinkod i låtobjektet | 2147 | 2147 | 2147 |
| Initierade data inklusive patchström | 3554 | 3554 | 3554 |
| Varav patchström | 1337 | 1337 | 1337 |
| BSS | 14338596 | 14338596 | 14338596 |
| Packad Win32-spelare | 3126 | 3126 | 3126 |

Kör `--pack-exe` med `--size-budget 24 --optimize-calls --outline`.
Båda körningarna byggde 182 kandidater och helrenderade referensen och
vinnaren. Vinnaren använde Crinkler 3.0b FAST, HASHTRIES 1, HASHSIZE 64
och ORDERTRIES 1000. NASM-källan för den nya gränsen flyttade en lokal
etikett förbi bakåthoppet. Båda EXE-filerna och separata återbyggen
var byteidentiska med vinnaren från §121.
