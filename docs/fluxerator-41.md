# Fluxerator i fas 41

Lokalt mätunderlag och PCM-referens enligt [fas 37](fluxerator-37.md). Samma exporterade låt med 14 spår, 44 100 Hz och 5 968 421 stereosample. Crinkler 3.0b INSTANT, HASHTRIES 1, HASHSIZE 4, NASM 3.02 och Windows SDK 10.0.26100.0.

Kör `synthen --export-variants Fluxerator.json UT --dsp`. Bygg native, dsp-kernels, dsp-normal-dsp-kernels-direct och tillgängliga dsp-arrays-, dsp-patch- och dsp-both-varianter med tools/build-song.ps1. Mättiden avser en körning av exporten och dessa byggen inklusive filhantering, före separat ljudkontroll. Värden för BSS avser extra reserverat arbetsminne för just den valda varianten. Varje ny vinnare kontrolleras med tools/render-pcm.ps1 och SHA256 mot den tidigare Synthen-renderingen.

| Steg | Minsta verifierade EXE | Extra BSS | Byggen | Tid |
|---|---:|---:|---:|---:|
| Före 41 | 6 675 B | 0 B | – | – |
| 41.1 | 6 566 B | 531 B | 6 | 1,31 s |
| 41.2 | 6 566 B | 531 B | 9 | 1,89 s |

## Arrayadresser

59 deskriptorer med samma typ lagrades tidigare som 531 byte. Med 16-bitars längder och 13 basbyten med varsin nollmarkör räcker 157 byte. En enda startloop bygger den vanliga layouten i BSS. Den packade vinsten inklusive avkodaren blev 109 byte med delade DSP-kärnor och direkt normalisering. Native minskade från 7 076 till 6 976 byte och DSP-kärnor med spegel från 6 701 till 6 608 byte. Dubbelrenderingen tog 186,31 s och gav identisk PCM.

## Patchströmmar

Varje ACTIVE i denna låt läser en enda plats och avslutar strömmen. Att utelämna antal och efterföljande END sparade 28 byte för 14 förekomster. En END finns kvar. Storleken gick från 2 232 till 2 204 byte. Den separata patchvarianten behöver inget extra BSS. Den gav 7 066 byte för native, 6 701 med delade DSP-kärnor och 6 658 med kärnor och direkt normalisering. Det sistnämnda sparade 17 byte jämfört med samma väg före fas 41. Dubbelrenderingen tog 220,44 s och gav identisk PCM. Mätningen gjordes på prototypen med samma EXE-hash som den slutliga patchvarianten.

Även två lokala försök att komprimera alla patchbyte före uppstart prövades på referensens DSP-kärnor med direkt normalisering. Nollmasker gav minst 6 906 byte och korta bakåtreferenser minst 6 735 byte. Båda blev större än 6 675 byte med Crinkler och ingår inte i sökningen. Dessa storleksprov ljudverifierades inte.
