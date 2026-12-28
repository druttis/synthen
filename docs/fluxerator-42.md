# Fluxerator – förstudie inför fas 42

På `9b77c0a` gav en loop för åtta reverbtappar 343 byte mindre packad EXE. Sammanförda oscillatorer och filter ökade storleken i båda jämförelserna. Ordinarie importör är oförändrad.

| Import | Unika DSP-källor | EXE med Crinkler | Bygge / ljudkontroll, s |
|---|---:|---:|---:|
| [Kontroll från fas 41](fluxerator-41.md) | 33 | 6 533 B | 16,28 / 212,58 |
| Gemensamma VCO och VCF | 25 | 6 647 B | 16,67 / 191,83 |
| Loopad reverb | 32 | 6 190 B | 14,23 / 261,62 |
| Båda | 24 | 6 299 B | 14,37 / 265,25 |

Samma exportör med `--pack-exe` och `--size-budget 0`. Körningarna överlappade, så tiderna visar arbetskostnaden ungefärligt. Alla tre experimentens referensrenderingar matchade fas 41 över 5 968 421 stereosamples. Packaren verifierade varje vinnare mot respektive rendering. Kandidaten på 6 153 B med utökad precision avvisades för avvikande PCM. Ljudjämförelsen gäller Synthen. Ljudlikhet mot originalspelaren i 4klang har inte fastställts.

## Statisk kod före packning

Jämförelsen gäller 4klangs låtspecifika bygge och Synthens experiment med enbart reverbloopen (`compact-byte`). I experimentet ersattes åtta utrullade tappar med en loop i samma ordning, separata index och dämpningstillstånd, en gemensam buffert med steg 1 642 och individuella längder. De två längdserierna skiljer 24 samples per tapp. Det var ett låtspecifikt försök. Använd ordinarie import som fortsatt kontroll.

| Familj | 4klang instruktioner | Synthen instruktioner | 4klang byte | Synthen byte | Avrundningspar i Synthen | Upprepade instruktioner i Synthen |
|---|---:|---:|---:|---:|---:|---:|
| ENV | 46 | 1 162 | 116 | 2 950 | 57 | 601 |
| VCO | 90 | 927 | 234 | 2 459 | 133 | 268 |
| VCF | 40 | 430 | 108 | 1 243 | 40 | 129 |
| DLL inklusive reverb | 72 | 885 | 199 | 2 277 | 34 | 405 |
| Totalt | 248 | 3 404 | 657 | 8 929 | 264 | 1 403 |

### Mätmetod och begränsningar

Assemblera med NASM `-f win32` och disassemblera motsvarande COFF-intervall med NDISASM `-b 32`. För 4klang räknas sektionerna `.g4kcod` med suffix a för ENV, b/p/t/s för VCO inklusive vågformer, c för VCF och f för DLL. I Synthen följs opkodernas hopptabell till varje nods start och fram till nästa nodstart. Alla interna alternativ ingår. Gemensamma hjälprutiner och huvudtolken ligger utanför urvalet. Arbetsfördelningen mellan noder och hjälprutiner skiljer sig. Antalen mäter lagrad kod före länkning, varken exekverade instruktioner per sample eller möjlig besparing efter Crinkler.

ENV Main ensam omfattar 1 831 byte med sju alternativa fortsättningar. Börja därför med ENV. Ett avrundningspar är direkt följande `fstp dword [ebx]` och `fld dword [ebx]`, totalt 1 056 byte för alla par. En lagring kan krävas för korrekt precision.

För upprepningar jämfördes glidande fönster med åtta instruktioners objektbyte inom samma familj, separat för DLL och reverb. Varje instruktionsposition i senare träffar räknades en gång. Relokeringar och registerberoenden kan hindra delning. Upprepningar och avrundningspar kan överlappa.
