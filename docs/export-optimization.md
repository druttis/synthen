# Storlek och ljud vid låtexport

Mätning 26 december 2026 med Win32-värden i `tools/play.asm`, AGM 1.0.2 och Crinkler 3.0b. Siffrorna avser hela EXE-filen i byte. Alla mätningar använder standardprecision. Varje låt exporteras med samma noter, röstkapacitet, slumpfrö och effekter inom raden.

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

Compact ersätter bevisat konstanta Global-läsningar med flyttalets bitmönster. Det sker efter den vanliga grafoptimeringen. En villkorsgren som först då blir konstant kan finnas kvar. Delade läsare som möter olika källor behåller ordinarie kopiering. Utgivare körs fortfarande så att tillstånd, återkoppling och slumpordning bevaras.
