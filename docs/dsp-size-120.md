# Mindre skriptkod för loopar och vågformer

## Resultat

Samma lokala Fluxerator-shared.json vid 44 100 Hz med OFF 255 och samma
verktyg som i [§119](patch-cursor-119.md). NASM 3.02, tools/play.asm och
Crinkler 3.0b FAST, HASHSIZE 64, HASHTRIES 1, ORDERTRIES 1000.
Maskinkod, data och BSS avser låtobjektet. EXE inkluderar uppspelning.

| Byte | §119 | §120 | Minskning |
|---|---:|---:|---:|
| DLL-rutin | 416 | 364 | 52 |
| VCO-rutin | 370 | 348 | 22 |
| All maskinkod | 2274 | 2178 | 96 |
| Patchström | 1362 | 1337 | 25 |
| Alla initierade data | 3579 | 3554 | 25 |
| BSS | 14338696 | 14338596 | 100 |
| Packad spelare | 3197 | 3150 | 47 |

Crinklers uppskattning per rutin gick från 261,1 till 224,6 byte för
DLL och från 197,7 till 185,4 för VCO. Komprimeringsmodellen ändras
med hela indata. Det är filstorleken som avgör.

## Vilka fält försvann?

De 25 DLL-posterna hade vardera sex normaliserade reglage, en slotadress,
ett tabellindex, antal tappar och en flagga för val av övre gräns.
Reglagen tar 150 byte. Flaggans 25 byte och motsvarande 100 byte i
parameterspegeln försvinner. De 24 VCO-posterna behåller sina 216 byte
för sex reglage, en adress och två styrfält per anrop. Opkoderna tillkommer.

I den typade koden begränsar ett inledande villkor räknaren till de
iterationer som faktiskt når läsningen. För varje anrop kontrollerar
exportören hela den nåbara delen av den konstanta u16-tabellen.
Här läser varje anrop ett värde från index 17–30 eller åtta värden
från index 1 eller 9. Alla är positiva och högst 59684 respektive
7460. Därför kan både indexkontrollen och längdvillkoret försvinna.
Den tillfälliga gränsen har inga andra användare. Exportören tar bort
dess båda skrivningar och valet av gräns före operandkodning.
Buffertens dynamiska index har kvar sina skydd.

VCO hade åtta vägar till samma lagring. Skriptets ASM-pass flyttar
lagringen till en gemensam fortsättning när samtliga inkommande hopp
och fallthrough slutar likadant. Vid efterföljande begränsning till samma
slot kan värdet ligga kvar på stacken. Omvänd laddningsordning och
`fxch st2` ger samma stackdjup. AL kan även återanvändas över en
villkorlig nollställning. Direkta returer för switch enligt §102 får
företräde. Den generella regeln delar också lagringar i andra skript.

## Isolerade länkprov

Proven nedan ändrade bara angivna delar i §119:s genererade ASM.
De användes för att mäta storlek och genomgick ingen helrendering.

| Ändring | Maskinkod | Patchström | EXE |
|---|---:|---:|---:|
| Enbart tabellindex | 2265 | 1362 | 3194 |
| Även längdvillkor och döda skrivningar | 2226 | 1362 | 3164 |
| Även borttagen flagga i DLL | 2225 | 1337 | 3151 |
| Bara VCO med gemensam lagring | 2260 | 1362 | 3195 |
| VCO med stack och återanvänt AL | 2252 | 1362 | 3193 |
| DLL och VCO tillsammans | 2203 | 1337 | 3146 |
| Dessutom gemensam byte för VCO:s styrfält | 2202 | 1313 | 3147 |

Att slå ihop VCO:s styrfält kostade en extra bitkontroll. Kombinationen
blev en byte större med Crinkler. Den generella optimeringen gav 25 byte
mindre maskinkod men fyra byte större EXE än det avgränsade provet på
enbart DLL och VCO. Ett separat prov som även delade adressladdningen
före en gemensam lagring i VCF sparade ytterligare 16 kodbyte och
en packad byte mot den generella lösningen. Det ingår inte i exporten.

## Verifiering

Kör `--pack-exe Fluxerator/Fluxerator-shared.json result.exe --crinkler <sökväg> --size-budget 24 --optimize-calls --outline`.
Vinnaren var `vm-cursor-mono-dec-inline-ret+data+data-FAST-64-1000`.
182 byggen, två helrenderingar enligt §94 och byteidentiskt återbygge
av EXE med rapport. Separata länkprov på samma spelarobjekt med
HASHTRIES 25 och ORDERTRIES 2000 gav FAST 3146, SLOW 3143 och
VERYSLOW 3139 byte. De ligger utanför ordinarie sökbudget.

Ordinarie tester använder syntetiska skript. Riktade Win32-prov täcker
bland annat olika tabellgränser i samma rutin, läsbar gräns efter loopen,
grenarnas utvärdering genom hela exportkedjan och ett redan levande
x87-värde under begränsningen.
