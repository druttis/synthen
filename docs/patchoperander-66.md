# Kortare patchoperander

Alla sex regler från [mätningen i §65](datagranskning-65.md) används nu i Float32-kandidaten `stack-compact`. Fluxerator når handprovets **6 695 byte**. Beacon behåller samma storlek. Resultaten gäller NASM Win32 före länkning, utan värd, BSS eller Crinkler.

| Relativ dispatch i frekvensordning | Instruktioner | Kod | Data | Totalt | Därav patchström |
|---|---:|---:|---:|---:|---:|
| Fluxerator §64 | 965 | 2 864 | 4 006 | 6 870 | 1 644 |
| Fluxerator §66 | 976 | 2 897 | 3 798 | 6 695 | 1 396 |
| Beacon §64 och §66 | 422 | 1 273 | 1 381 | 2 654 | 119 |
| Original 4klang Fluxerator | 548 | 1 434 | 3 097 | 4 531 | 921 |

Patchströmmen krymper med 248 byte. En tabell på 40 byte och 33 extra kodbyte ger en nettobesparing på 175 byte. Avståndet till originalet är nu 1 463 byte kod och 701 byte data. Den separata LZ-studien ingår inte.

## Hur exportern väljer format

Efter den lokala x87-optimeringen följer exportern opkodalias och hopptabell till varje faktisk rutin. Beslutet omfattar alla lagrade anrop till rutinen. Opkoderna, deras frekvenser och antalet rutiner behålls. NASM löser patcharnas startadresser. Exportern räknar om längden på eventuella Global-prefix före uppdelning i separata strömmar.

- En direkt multiplikation efter en Float32-laddning kan läsa en signerad byte genom den befintliga spegeln. Faktorn måste återges bitexakt med skala 1/64. Produkten dubbleras på x87-stacken före nästa lagring. I Fluxerator sparar det 93 operandbyte.
- Upprepade Float32-värden kan få en gemensam tabell per rutin. Jämförelsen använder alla 32 bitar. Tjugo värden ersätts med tjugo index och tio tabellvärden. Båda floatreglerna kräver att besparingen täcker avkodning, eventuell tabell och en reserv för växande hopp.
- En ledig hög bit i ett basindex och en oanvänd bit i ett flaggfält sparar 25 respektive 24 byte. Extra läsare som kan observera packade bitar hindrar ändringen.
- En avslutande adress får saknas när alla möjliga kontrollvägar för anropet hoppar över den och tar samma väg förbi pekarökningen. Det gäller 20 respektive 26 anrop i de två exemplen från §65.

Varje rutin kan använda högst en flyttalsomkodning, en flaggomkodning och en villkorlig slutadress i detta pass. Delade kodsvansar, okända referenser och breda opkoder kan hindra optimeringen. Snabbexporten och övriga kandidater använder tidigare format.

## Verifiering

Bygg med `cargo build --release --bin synthen`. Använd samma lokala §62-import och Beacon som i [§64](kodval-64.md) med `synthen --export-variants LÅT KATALOG --byte-pool --opcode-orders`. Assemblera med NASM och mät enligt §60. Samtliga tre opkodordningar och fem layouter assemblerades för båda låtarna. Alla sex regler träffade i de femton Fluxerator-varianterna.

Fullständig stereo för `stack-compact-relative-frequency` jämfördes enligt §64. SHA-256 över samtliga 47 747 368 PCM-byte för Fluxerator och 23 040 000 för Beacon matchade respektive referens. Även Fluxerators `stack-compact-split-relative-frequency` gav samma PCM. Ingen manuell lyssning eller tidsjämförelse.

Kör `cargo test --release --lib` och `cargo test --release --test compact_stack -- --include-ignored` med Win32-verktygen. Tester omfattar bland annat olika opkodalias för samma rutin, Global-prefix, överlappande läsningar, båda tecknen på noll, olika NaN-bitmönster, adressgränser samt en egen nod med återkommande Float32-värden i samtliga opkodordningar.
