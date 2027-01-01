# Kompakt spelare för en röst per spår

Packaren behåller den generella spelaren och jämför med en mindre variant
när notspåren har en röst var och gemensam stereomaster. Mono i de interna
namnen syftar på röstfördelningen. Utdata är fortfarande stereo.
`src/export/mono.rs` avvisar bland annat dynamisk transport, Global, Value,
historik, separata velocity-data, ljudingångar på spår och extra FX-routing.

## Hur varianten fungerar

* Spår med bara en röst behöver ingen separat stereosumma på CPU-stacken.
  Läs varje aktiv röst direkt, kontrollera exponenten per kanal och summera
  ändliga värden till masterns indata. Mastern körs även under tystnad.
* EAX väljer sektion. Varje sektion har separat minne även vid delat
  instrument. Den största sektionens längd i ord blir gemensamt avstånd.
  Det tar bort bastabellen. Startvärden skrivs med de nya adresserna.
  Högst 16 MiB extra utfyllnad tillåts. Destinationsfältet utgår också.
* En rad har ett helt antal sample plus en rest r/d. Sätt steget till
  avrundning uppåt av r × 2³² / d. Carry ger ett extra sample. Om antal
  rader gånger (steg × d − r × 2³²) är mindre än 2³² blir felet mindre
  än 1/d även på sista raden. Därmed kan det aldrig passera nästa heltal.
  Vid osäkerhet används standardspelaren.
* Om 0x3f800000 redan finns i konstantpoolen använder exp2 samma bitar.
  Vid packning provas upp till tre extra FAST-länkningar per adresseringsmodell,
  med vanlig ström eller implicit FSTO respektive FLD.

## Mätning

Samma lokala Fluxerator-shared.json, verktyg och kommandorad som
[§114](export-114.md), 44 100 Hz och OFF 255. Maskinkod, data och BSS avser låtobjektet utan uppspelningskod.
EXE inkluderar WinMM-värden. Alla storlekar i byte.

| Variant | Maskinkod | Initierade data | BSS | Crinklad EXE |
|---|---:|---:|---:|---:|
| §114 och §115 | 2525 | 3738 | 5980640 | 3496 |
| Kompakt spelare med delad konstant | 2323 | 3663 | 14339032 | 3354 |

Vinnaren med implicit FSTO använder 238884 ord per sektion. Ökad BSS är
8358392 byte, cirka 7,97 MiB. Patchströmmen är kvar på 1446 byte.
Crinklers /REPORT uppskattar den till 922 byte och seq_render till 194.
Den ordinarie spelaren finns kvar med sin mindre minnesallokering.

En inledande bred sökning gav 3358 byte. Slutlig sökning gav 3375 med
vanlig ström och 3354 med både FSTO och FLD. Av 178 byggen misslyckades
inget. Referens och vinnare helrenderades enligt §94. Övriga 176
ljudtestades inte. Återbygge med /REPORT gav byteidentisk EXE.
Packningen använde opt-level 0 för Rust-paketet. Ordinarie release gav
identisk snabbexport av låten och startpatchen.

Ett separat länkprov på samma spelarkod med HASHTRIES 25, HASHSIZE 64 och
ORDERTRIES 2000 gav FAST 3348, SLOW 3360 och VERYSLOW 3353. Detta är
storleksprov utanför ordinarie sökning. Spelarna startades inte.
