# Kompakt DSP i Win32-exporten

Välj ett storleksläge i F6 eller kör `--pack-asm` eller `--pack-exe`. Packaren utgår från den specialiserade exportens nodkod i standardordning. Den provar högst tio ytterligare grundkandidater per projekt. Välj **Outlining** eller `--outline` för att även pröva den parametriserade operandströmmen i kombinationerna. Snabb ASM och editorns ljudmotor är oförändrade.

De nya kandidaterna får ingen egen inliningsökning. Ordinarie strategier, inlining och extrabudget behåller sina tidigare startpunkter. Identiska ASM-byggen räknas en gång. Packaren bygger först, jämför hela EXE-filens storlek och prövar ljudet i storleksordning. Vid lika storlek har den tidigare verifierade vinnaren företräde. En avvikelse i ett enda PCM-byte räcker för att förkasta en kandidat.

## Representationer

| Kandidat | Vad som prövas |
|---|---|
| native | Ordinarie direktkod som ljudreferens |
| dsp-bytecode | En gemensam tolk för lönsamma raka x87-block, med fullständiga literaladresser |
| dsp-indexed | En byte per literalindex när tabellen ryms |
| dsp-implicit | Egna instruktioner för ofta använda platser relativt aktuell instans |
| dsp-kernels | Delade beräkningar för upprepade delaytappar och filter |
| dsp-round | Bevara nödvändig f32-avrundning och slå ihop överflödiga återläsningar |
| dsp-route | Återanvänd värden på x87-stacken och läs operander direkt ur minnet |
| dsp-stack | Kombinera avrundnings- och stackförsöken |
| dsp-shared | Delad x87-kod med parametriserade anrop enligt [outlining](outlining.md) |
| dsp-native-shared | Pröva stackförsöken tillsammans med delade rutiner |
| dsp-mixed | Ge tolken första valet före den parametriserade operandströmmen på kvarvarande kod |

En ström slutar med opcode 0. De återstående koderna tilldelas efter användningsfrekvens. Anropet följs av ett kort hopp över högst 126 instruktions- och operandbyte plus slutmarkören. Tolken sparar EAX och ECX och använder returadressen för att hitta programmet. Den ändrar inte heltalsflaggorna. Varje instruktion har ett känt minsta stackdjup och en känd djupändring. Summan över blocket begränsar ingående djup så att inget mellanresultat kräver ett nionde x87-register.

En kostnadsuppskattning fördelar kostnaden för gemensamma rutiner och tabellposter över deras användningar. Tolken utelämnas när besparingen inte täcker den sammanlagda kostnaden. Vid osäker adressering eller kontrollöverföring stannar operationen i direktkod. För delade delay- och filterblock får lokala hopp bara flyttas om alla beroenden stannar i blocket. Varje anrop behåller sin egen minnesbindning.

## Reproducera mätningen

Använd en ny katalog för varje låt och precision. Nedanstående kommandon kör den lokalt genererade koden på Windows och kräver Rust, Python 3, NASM, Windows SDK med x86-bibliotek och Crinkler. Python används bara för mätningen. Kör endast ASM från en betrodd export.

```powershell
cargo build --release --locked
$cr = 'C:\tools\crinkler30b\Win64\Crinkler.exe'
./target/release/synthen.exe --export-variants demos/songs/song.json target/dsp-song --dsp
python -B tools/measure-dsp.py target/dsp-song $cr
```

För utökad precision lägger du till `--extended` efter `--dsp`. Uteblivna eller identiska kandidater får ingen separat fil. Dessa ASM-filer är mätunderlag och saknar packarens godkännande för publicering.

Mätverktyget länkar samtliga spelare innan första ljudkontrollen. Rader med `BUILD` visar namn, stereoramar, samplingsfrekvens, rå kod, data, oinitierat minne, packade byte, skillnad mot referensen och ASM-filens SHA-256. Tre varv körs sekventiellt med omvänd ordning i andra varvet. Första varvet kontrollerar även en andra rendering i samma process. Varje körning kontrollerar ABI, buffertgränser och hela ljudströmmen. `RESULT` visar namn, packade byte, minsta tid, median, största tid i sekunder samt median i nanosekunder per stereoram. QPC mäter endast renderingsanropet. Kör inga andra byggen eller renderingar under mätningen.

## Mätning av kompakt DSP

Basen var e84397a med ändringarna i §24. Vi jämförde distinkta varianter från `--export-variants --dsp` med f32, ordinarie spelare och samma låtdata. Datorn hade en Intel Core i5-14400F. Byggena använde NASM 3.02, Windows SDK 10.0.26100.0 och Crinkler 3.0b med `/COMPMODE:INSTANT /HASHTRIES:1 /HASHSIZE:4`. Tiderna gäller själva renderingen. BSS är reserverat minne. Storlekar anges i byte.

Vi körde 40 spelare fyra gånger vardera, varav tre tidsmätningar per spelare. Alla gav bitidentisk PCM inom respektive låt. Återbygge med `tools/build-song.ps1` från sparad ASM med kontrollerad SHA-256 gav samma packade storlek för den minsta varianten i varje tabell.

På den lokala Fluxerator-grafen sparade delade DSP-rutiner 364 byte (5,3 %). Färre råa kodbyte gav inte alltid en mindre EXE. Ingen bytekodskandidat vann och varken 5 KiB eller 4 KiB nåddes. Tiderna varierade kraftigt även mellan körningar av samma spelare. Tre mätningar räcker inte för att generalisera hastighetsvinsten till andra låtar. Jämförelsen gäller denna grupp av DSP-varianter, inte alla tänkbara kombinationer i packaren.

För [den syntetiska kaskaden](../tests/support/dsp-cascade.json) gav även CLI med `--size-budget 2 --outline` samma vinnare. Alla 25 byggen slutfördes före ljudkontrollen. Referensen och den minsta kandidaten räckte för beslutet (två renderingar).

### Syntetisk kaskad

48 000 stereoramar vid 48 000 Hz.

PCM SHA-256 `f3b2c49711962f8f33b44f66c2c8ac4150ec535ef5f27808200d570dd5d683e9`

| Variant | Kod | Data | BSS | EXE | Δ byte | Median s | Min–max s | ns/ram | Δ tid |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| native | 3542 | 141 | 454889 | 1553 | +0 | 1,041 | 1,027–1,067 | 21691,0 | +0,0 % |
| dsp-bytecode | 3404 | 143 | 455025 | 1676 | +123 | 1,062 | 1,036–1,068 | 22127,7 | +2,0 % |
| dsp-implicit | 2982 | 141 | 455449 | 1739 | +186 | 1,143 | 1,125–1,243 | 23806,4 | +9,8 % |
| dsp-indexed | 3100 | 143 | 455329 | 1703 | +150 | 1,096 | 1,090–1,108 | 22831,8 | +5,3 % |
| dsp-kernels | 2006 | 141 | 456425 | 1482 | -71 | 1,074 | 1,030–1,078 | 22374,3 | +3,2 % |
| dsp-mixed | 2156 | 143 | 456273 | 1564 | +11 | 1,075 | 1,048–1,091 | 22398,5 | +3,3 % |
| dsp-native-shared | 1918 | 141 | 456513 | 1503 | -50 | 1,093 | 0,923–1,172 | 22763,1 | +4,9 % |
| dsp-round | 3406 | 141 | 455025 | 1552 | -1 | 1,074 | 1,043–1,103 | 22374,7 | +3,2 % |
| dsp-route | 3308 | 143 | 455121 | 1543 | -10 | 1,092 | 1,053–1,151 | 22755,8 | +4,9 % |
| dsp-shared | 2562 | 141 | 455869 | 1597 | +44 | 0,995 | 0,968–1,055 | 20737,9 | -4,4 % |
| dsp-stack | 3172 | 143 | 455257 | 1548 | -5 | 1,102 | 1,038–1,175 | 22962,1 | +5,9 % |

### song.json

737 280 stereoramar vid 48 000 Hz.

PCM SHA-256 `ec5c325089da2e1edecf3f3f666bc700526f02cfd03e5cb3f59864aefdedb0be`

| Variant | Kod | Data | BSS | EXE | Δ byte | Median s | Min–max s | ns/ram | Δ tid |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| native | 3034 | 557 | 6344973 | 2209 | +0 | 1,406 | 1,276–1,662 | 1906,6 | +0,0 % |
| dsp-bytecode | 2988 | 559 | 6345017 | 2368 | +159 | 2,195 | 1,897–2,444 | 2977,1 | +56,1 % |
| dsp-indexed | 2976 | 559 | 6345029 | 2368 | +159 | 2,122 | 1,980–2,268 | 2878,1 | +51,0 % |
| dsp-kernels | 3012 | 559 | 6344993 | 2274 | +65 | 1,448 | 1,427–1,542 | 1963,3 | +3,0 % |
| dsp-native-shared | 2824 | 559 | 6345181 | 2288 | +79 | 1,672 | 1,569–1,689 | 2267,4 | +18,9 % |
| dsp-round | 2982 | 557 | 6345025 | 2215 | +6 | 1,495 | 1,402–1,559 | 2027,8 | +6,4 % |
| dsp-route | 2928 | 559 | 6345077 | 2213 | +4 | 1,499 | 1,435–1,582 | 2032,8 | +6,6 % |
| dsp-shared | 3008 | 559 | 6344997 | 2238 | +29 | 1,599 | 1,587–1,786 | 2168,6 | +13,7 % |
| dsp-stack | 2876 | 559 | 6345129 | 2217 | +8 | 1,380 | 1,358–1,557 | 1871,2 | -1,9 % |

### Glass-Harbor.json

1 404 878 stereoramar vid 48 000 Hz.

PCM SHA-256 `a0c34d7d4857b9552f95aaeb3ec4b8307bae61a5b0f212744221dd207b4369d1`

| Variant | Kod | Data | BSS | EXE | Δ byte | Median s | Min–max s | ns/ram | Δ tid |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| native | 6156 | 1363 | 11379985 | 3665 | +0 | 3,451 | 3,354–3,489 | 2456,1 | +0,0 % |
| dsp-bytecode | 5938 | 1361 | 11380205 | 3935 | +270 | 5,742 | 4,738–6,152 | 4087,2 | +66,4 % |
| dsp-indexed | 5814 | 1361 | 11380329 | 3917 | +252 | 5,052 | 4,524–6,233 | 3596,0 | +46,4 % |
| dsp-kernels | 5992 | 1363 | 11380149 | 3728 | +63 | 2,938 | 2,923–3,116 | 2091,2 | -14,9 % |
| dsp-native-shared | 5738 | 1361 | 11380405 | 3722 | +57 | 3,156 | 3,053–3,383 | 2246,3 | -8,5 % |
| dsp-round | 6028 | 1363 | 11380113 | 3679 | +14 | 3,104 | 2,918–3,338 | 2209,4 | -10,0 % |
| dsp-route | 5894 | 1361 | 11380249 | 3699 | +34 | 3,190 | 2,919–3,330 | 2270,6 | -7,6 % |
| dsp-shared | 6142 | 1361 | 11380001 | 3715 | +50 | 2,964 | 2,744–3,460 | 2109,8 | -14,1 % |
| dsp-stack | 5766 | 1361 | 11380377 | 3692 | +27 | 3,274 | 3,247–4,183 | 2330,1 | -5,1 % |

### Fluxerator-graph.json

5 968 421 stereoramar vid 44 100 Hz.

PCM SHA-256 `4331d15ad3369e12960ac2e45977bb9face3f1cedb6cf0366c54a4f773cc0cd1`

| Variant | Kod | Data | BSS | EXE | Δ byte | Median s | Min–max s | ns/ram | Δ tid |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| native | 14696 | 5316 | 53271808 | 6912 | +0 | 141,321 | 88,091–155,145 | 23678,1 | +0,0 % |
| dsp-bytecode | 14162 | 5314 | 53272344 | 7542 | +630 | 112,228 | 101,908–194,440 | 18803,6 | -20,6 % |
| dsp-implicit | 13920 | 5316 | 53272584 | 7585 | +673 | 102,685 | 100,984–195,312 | 17204,7 | -27,3 % |
| dsp-indexed | 13924 | 5316 | 53272580 | 7480 | +568 | 103,107 | 101,169–155,986 | 17275,4 | -27,0 % |
| dsp-kernels | 10740 | 5316 | 53275764 | 6548 | -364 | 87,692 | 85,791–92,336 | 14692,7 | -37,9 % |
| dsp-mixed | 13806 | 5314 | 53272700 | 7425 | +513 | 145,496 | 135,381–161,668 | 24377,6 | +3,0 % |
| dsp-native-shared | 10256 | 5316 | 53276248 | 6622 | -290 | 135,461 | 124,948–149,535 | 22696,3 | -4,1 % |
| dsp-round | 14438 | 5314 | 53272068 | 6917 | +5 | 144,468 | 138,675–152,982 | 24205,4 | +2,2 % |
| dsp-route | 14180 | 5316 | 53272324 | 7002 | +90 | 152,911 | 144,936–158,817 | 25620,0 | +8,2 % |
| dsp-shared | 13792 | 5316 | 53272712 | 6926 | +14 | 147,498 | 139,117–155,149 | 24713,1 | +4,4 % |
| dsp-stack | 13926 | 5314 | 53272580 | 7006 | +94 | 150,696 | 121,312–158,899 | 25248,9 | +6,6 % |
