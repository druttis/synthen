# Storlek och ljud vid låtexport

Mätning 26 december 2026 med Win32-värden i `tools/play.asm`, tidigare byggkedja och Crinkler 3.0b. Siffrorna avser hela EXE-filen i byte. Alla mätningar använder standardprecision. Varje låt exporteras med samma noter, röstkapacitet, slumpfrö och effekter inom raden.

| Låt | Specialized | Shared | Hybrid | Compact | Bäst med anropssökning |
|---|---:|---:|---:|---:|---:|
| Shared Motion | 2197 | 2197 | 2197 | 2173 | 2154 |
| song.json | 2210 | 2210 | 2210 | 2210 | 2175 |
| Relay Room | 3665 | 3665 | 3665 | 3670 | Ej mätt |
| Shared Motion med Voice Management av | 2162 | 2162 | 2162 | 2116 | Ej mätt |

Sista raden visar ett separat musikaliskt val. En fast röst per spår kapar överlappande utklingningar och kan därför förändra ljudet. Jämför bara storlekar inom samma rad när ljudet ska bevaras.

## Ett anropsmål i taget

Varje kolumn nedan utgår från en oförändrad bas. Alla direkta anrop till den angivna rutinen ersätts samtidigt. Tomma rutor betyder att rutinen saknas i den aktiva spelaren. Identisk förbehandlad kod mäts bara en gång.

| Rutin | Shared Motion specialized | Shared Motion compact | song.json specialized |
|---|---:|---:|---:|
| `history_store` | 2206 | 2179 |  |
| `random_float` | 2202 | 2179 | 2205 |
| `render_section` | 2209 | 2182 | 2215 |
| `resume_0` |  |  | 2211 |
| `seq_render` | 2183 | 2154 | 2196 |
| `seq_send` | 2204 | 2180 | 2202 |
| `vm_exp2` | 2197 | 2175 | 2215 |
| `vm_fract` | 2200 | 2180 |  |
| `vm_run` | 2202 | 2175 | 2207 |
| `vm_sin` | 2192 | 2176 | 2195 |
| `vm_to_int` | 2203 | 2179 |  |

För song.json vann kombinationen `vm_sin`, `seq_render`, `random_float` och `vm_run`. För Shared Motion vann compact med enbart `seq_render` inlinad.

Det räcker inte att räkna instruktioner. I Shared Motion sparade inlining av `seq_render` 19 byte i compact medan inlining av `random_float` ökade storleken med 6 byte. I song.json sparade samma slumprutin 5 byte. Sökningen kombinerar stegvis de rutiner som var för sig gav en mindre fil. Den är inte uttömmande.

## Verifiering

Kör `cargo build --release --locked` och följ [packningsguiden](../demos/README.md#jämför-inlining-efter-packning). Använd samma Crinkler-version för jämförbara resultat. Med `pwsh -File tests/inline-asm.ps1` jämförs råa stereoramar från NASM med och utan förbehandling, efter varje enskild ändring och efter en kombination. Ljudet verifieras före packning. Packningsskriptet startar aldrig den färdiga EXE-filen.

## Tidig konstantvikning i compact

Mätning mot version `208aaac` med samma inställningar, utan `-OptimizeCalls`. Ett ord i `VOICE_WORDS` är fyra byte reserverad DSP-lagring för låtens samtliga sektioner och röster. Det måttet är separat från hur många byte som behöver lagras i EXE-filen.

**Fast modulation** använder en kopia av Shared Motion med samma noter och strängmodell. Första Global-lanen publicerar 0,25. Nästa dubblerar värdet och strängarnas `modin` har djupet 0,5. Resultatet 0,25 gör att en gren med en buffert på 257 värden och ett slumpanrop aldrig körs. **Dynamisk modulation** använder den ursprungliga oscillatorn i Shared Motion.

| Test | Röstord före → efter | ASM i byte med LF före → efter | Packad compact i byte före → efter |
|---|---:|---:|---:|
| Fast modulation | 17 494 → 16 453 | 30 743 → 29 337 | 2 206 → 2 139 |
| Dynamisk modulation | 16 462 → 16 458 | 30 383 → 30 383 | 2 173 → 2 179 |

Med fast modulation försvann 1 041 ord (4 164 byte), inklusive fyra kopior av den oanvända bufferten. Antalet anropsställen till `random_float` i den genererade koden minskade från två till ett. Med dynamisk modulation sparades ett ord per röst men den packade filen blev sex byte större. Därför jämför packaren även `compact-original` när källorna skiljer sig åt. I båda fallen gav compact före och efter ändringen och specialized exakt samma 240 000 stereoramar inom respektive test.

I Float32 räknar exportören om bindningarna efter varje förenkling. Därmed kan ett nytt konstant värde nå nästa Global-lane. Olika källor till en delad patch kräver samma värde bit för bit för att ersättas med en konstant. Vid osäker avrundning, till exempel för sinus, kan hela patchen få behålla sen ersättning. Utökad precision behåller också sen ersättning. Båda precisionslägena kan ta bort röstplatser för helt ersatta signaler.

### Upprepa mätningen

Ange sökvägar till två releasebyggen av Synthen. Skriptet använder en ny katalog under `target` och skriver `results.csv`, loggar, testlåten och exportfilerna. Renderingsjämförelsen körs separat.

```powershell
./tools/measure-compact.ps1 -Before target/pre13.exe -After target/release/synthen.exe -Crinkler 'C:\tools\crinkler30b\Win64\Crinkler.exe'
```

## Kort random och inlining

De tidigare mätningarna ovan använder den gamla generatorn. Den nya har 32 bitars tillstånd, använder de övre 16 bitarna som signerat utvärde och delar dem med 32768. Låtar med brus eller slumpad fas kan därför låta annorlunda även med samma frö. Rust och x87 följer samma nya sekvens.

NASM ger sex instruktioner på 15 byte inklusive ret. Inlining kopierar 14 byte per anropsställe och tar bort anropen samt rutinen. Tillstånd och skala använder ytterligare åtta byte arbetsminne. Initieringen ingår i EXE-mätningarna.

| Låt (specialized) | Anropsställen | Förut | Förut inline | Ny | Ny inline |
|---|---:|---:|---:|---:|---:|
| song.json | 1 | 2210 | 2205 | 2208 | 2203 |
| Relay-Room.json | 5 | 3665 | 3667 | 3671 | 3658 |

Här har bara `random_float` expanderats, med samma NASM-förbehandling som i `-OptimizeCalls`. Med den nya generatorn gav Win32-renderingen identiska stereobitar med och utan inlining och med båda bytepoolerna. Använd `tools/pack-song.ps1 -OptimizeCalls` för att jämföra även övriga anrop och kombinationer.
