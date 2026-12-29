# Livslängdsoptimering i stack-compact

**Fluxerator minskar med 219 byte till 6 476 byte före länkning.** Det sparar 211 byte instruktioner och två oanvända fyrabyteskonstanter mot [§66](patchoperander-66.md). Patchströmmen är kvar på 1 396 byte. Gemensamma lagringar även i VCF och OUT samt kortare kod i ENV ger ytterligare 21 byte jämfört med [handprovet](livslangd-67.md).

| Spelare | Instruktioner | Kodbyte | Databyte | Totalt |
|---|---:|---:|---:|---:|
| Fluxerator 4klang | 548 | 1 434 | 3 097 | 4 531 |
| Synthen §66 | 976 | 2 897 | 3 798 | 6 695 |
| Handprov §67 | 902 | 2 707 | 3 790 | 6 497 |
| Synthen §68 | 896 | 2 686 | 3 790 | 6 476 |
| Beacon §66 och §68 | 422 | 1 273 | 1 381 | 2 654 |

Kvar till originalet är 1 945 byte, varav 1 252 kod och 693 data. Mätningen följer [§60](instruktioner-60.md) med NASM Win32, COFF och NDISASM. Initierade data i kodsektionen räknas som data, för Fluxerator 46 byte. BSS, objektfilens metadata och packning ingår inte.

## Hur exportören väljer

Reglerna körs på Float32-kod efter operandval. De matchar instruktioner och kontrollerar användningen av register, flaggor, minne och lokala hopp. Samma rutin gäller för alla instanser av en definition. För att få ta bort en lokal lagring måste motsvarande plats vara privat i alla berörda anrop. Även ACTIVE och Global räknas som användare.

- Jämförelseflaggor, booleska mellanresultat och heltalstillstånd återanvänds där villkoren tillåter det. Grenar som slutar med samma lagring kan dela den vid sammanflödet.
- Läspositionen kan ligga kvar i EAX. Tabellvärden och samtliga instansers loopgränser begränsar index. För skrivindex krävs även känt startvärde, separata arrayområden och verifierad uppdatering med omslag. Den modulerade läsningen behåller sin kontroll.
- Ett redan avrundat tappvärde kan ligga kvar på x87-stacken när nästa laddning visar att stackdjupet ryms. Indirekta alias eller osäker bas stoppar omskrivningen.
- Tvåpotensskalning får passera en avrundning under begränsade villkor. En borttagen avrundning får aldrig användas som bevis för nästa. Exempelvis kan heltalet 16 777 217 följt av multiplikation med 2 och addition av 0,5 ge fel om båda avrundningarna försvinner. Avrundningen före `fract` finns kvar vid 1 − 2⁻²⁵.

## Verifiering

Kör `cargo test --release --lib` och på Windows `cargo test --release --test compact_stack -- --include-ignored`. 273 bibliotekstester godkändes, 16 ignorerades och samtliga sju integrationstester godkändes. Fallen täcker bland annat delade platser, överlappande avrundningsregler, gränsen före `fract`, indirekt adressering och bevarade indexkontroller.

Lokala underlag var Fluxerator-62.json och Beacon.json med `--export-variants`, `--byte-pool` och `--opcode-orders`. Alla 15 stack-compact-varianter per låt assemblerades. För `stack-compact-relative-frequency` matchade SHA-256 över hela stereoströmmen §66 för båda låtarna. Fluxerators `stack-compact-split-relative-frequency` gav samma resultat.

| Låt | PCM-byte | SHA-256 utan tidshuvud |
|---|---:|---|
| Fluxerator | 47 747 368 | `0e3af667675b3b48617a0a7115667ec682b0a22d4f5a93475751995594ad70ad` |
| Beacon | 23 040 000 | `47ba9231fd76ba2a3a74d88bc3324f747a9ce39419668acb2513282d388f9a46` |

Jämförelsen gäller Synthen mot §66. Ingen manuell lyssning, LZ eller Crinkler kördes. Låtar och exporter hålls lokala.
