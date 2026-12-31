# Intervallanalys för arrayindex

Exportern analyserar varje instans före packning av operander. Den följer heltalskonstanter, addition, subtraktion och nollstartade räknare med fast positiv gräns. Ett hopp förbi initieringen, en skrivning till samma räknarplats eller möjligt heltalsomslag stoppar beviset. Vid en förgrening tappar analysen information om uttrycksstacken. En åtkomst får bara använda direktadressering utan kontroll om den är säker i samtliga instanser.

På Fluxerator-shared försvinner fem av åtta kontroller i DLL. Tre läsningar och två skrivningar använder räknaren direkt. De tre kvarvarande kontrollerna skyddar tabellen med fördröjningstider och två åtkomster i ljudbufferten. Analysen drar inga slutsatser av villkor som begränsar en del av loopens varv.

## Mätning

Bas 736fd21, 44,1 kHz, NASM 3.02 win32, tools/play.asm, Crinkler 3.0b FAST 64 1000 med HASHTRIES 1. Sektionsstorlekar gäller låtobjektet utan värd och BSS. Alla storlekar anges i byte.

| Direkt --export-asm | Före | Efter |
|---|---:|---:|
| DLL | 497 | 456 |
| Maskinkod | 2630 | 2589 |
| Data | 3796 | 3796 |
| EXE med ursprungliga sektioner | 3696 | 3687 |

Med --pack-exe --optimize-calls --outline --size-budget 24 gav 152 byggen och två godkända helrenderingar enligt §94 följande resultat.

| Vinnande variant | Före | Efter |
|---|---:|---:|
| DLL | 496 | 455 |
| Maskinkod | 2748 | 2665 |
| Data | 3795 | 3795 |
| EXE | 3559 | 3548 |

Två kandidater med absoluta adresser och separata datasektioner nådde 3548 byte. Den valda varianten har inline fract och delad exp2. Föregående vinnare hade båda inline. Därför kommer 41 av de 83 sparade kodbytena från DLL. Skillnaden mot den tidigare uppmätta 4klang-spelaren på 2463 byte är 1085 byte.

## Verifiering

Kontrollera säkra och blandade instanser i tests/array_bounds.rs. Ett äldre test i tests/win32_player.rs använde exakt Float32-jämförelse även för Extended vid division med tre. Vid första samplet gav motorerna 17,333332 och 17,333334. Det ursprungliga fallet använder nu §94 och behåller den exakta Float32-jämförelsen. Samma arrayåtkomster med division med fyra kontrolleras exakt också i Extended.
