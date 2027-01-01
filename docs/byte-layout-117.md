# Bytefält och heltalsvägar i exporten

Packaren provar ytterligare en layout för den kompakta spelaren.
För skript med minst fyra instanser och tre bytefält hamnar kolumnen
med lägst maxvärde först. Lika maxvärden behåller sin inbördes ordning.
Alla poster och alla läsningar måste kunna flyttas tillsammans.
Både råa byte och index i normaliseringsspegeln får nya positioner.
Om en läsning är okänd eller ett fält är bredare behåller noden den gamla
layouten. Statiska VM-block berörs inte.

Två ändringar kortar också vanlig kodgenerering.

* Vid en gren på likhet eller olikhet med noll kan vi dubbla det lagrade
  bitmönstret i EAX. Då försvinner teckenbiten och bara ±0 ger ZF.
  NaN, subnormaler och oändligheter räknas därmed som skilda från noll.
* För `array[i] = j + 1` med bevisat giltigt index och heltalsoperander
  kan index och värde laddas direkt och värdet ökas med INC. Det ger
  32-bitars omslag utan omvägen via x87. En tidig version gav 3366 byte
  eftersom sparat ECX blockerade normaliseringsspegelns bas. Nu känner
  registeranalysen igen hela sekvensen inklusive återställning.
  Mellanliggande etiketter eller okända adresser blockerar återanvändning.

## Mätning

Samma lokala Fluxerator-shared.json, verktyg och flaggor som
[§114](export-114.md). Låtobjektet mäts separat från WinMM-värden.
EXE är hela den packade spelaren. Alla storlekar i byte.

| Variant | Maskinkod | Initierade data | BSS | Crinklad EXE |
|---|---:|---:|---:|---:|
| §114 och §115 | 2525 | 3738 | 5980640 | 3496 |
| [§116](compact-player-116.md) | 2323 | 3663 | 14339032 | 3354 |
| §117 | 2302 | 3663 | 14339032 | 3335 |

Försök på en kopia av föregående vinnare gav 3349 med heltalslagringen,
3348 med nolltestet och 3342 med båda. Av 40 prov med fältordning gav
den bästa 3346 på egen hand. Besparingar går inte att summera eftersom
Crinkler påverkas av omgivande byte. Den nya kandidaten ordnar om data
utan att minska antalet fält.

Vinnaren `vm-math-legacy-mono-fields-dec-inline-ret+data-FAST-64-1000`
återbyggdes med /REPORT till byteidentisk EXE. Alla 179 byggen lyckades.
Referens och vinnare helrenderades enligt §94. Övriga 177 ljudtestades
inte. Packningen använde opt-level 0 för Rust-paketet. Ordinarie release
gav identisk snabbexport av låten och startpatchen.
Ett separat länkprov med FAST, HASHTRIES 25, HASHSIZE 64 och ORDERTRIES
2000 gav 3331 byte. Detta ingår inte i standardsökningen. Ingen spelare
startades för uppspelning.

Crinkler tillskriver patchströmmen 918 av 3335 byte, DLL-koden 262,
VCO 204, seq_render 192 och ENV 123. De uppskattade kostnaderna beskriver
den här layouten. Att ta bort ett fält sparar inte nödvändigtvis dess
uppskattade kostnad. Nästa mätning bör skilja nödvändiga reglagevärden
från operander som kan härledas ur nodordning och minneslayout. Mät
kostnaden för att beräkna sådana adresser tillsammans med datavinsten.
