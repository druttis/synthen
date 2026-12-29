# Fluxerator före packning

**Patcharna står för 723 av 909 extra databyte.** I det lokala provet sparar sex ändringar i patchformatet 175 byte när avkodningen räknats med. Det sänker §64 från 6 870 till 6 695 byte. Börja med exakt skalning och villkorliga operander. Den ordinarie exportern är oförändrad.

## Avstämning mot originalet

Räkna COFF före länkning enligt [§60](instruktioner-60.md), utan värd och BSS. Båda använder 14 spår, 75 block per spår och 16 rader per block.

| Initierade data | 4klang | [Synthen §64](kodval-64.md) | Skillnad |
|---|---:|---:|---:|
| Notblock | 976 | 992 | +16 |
| Sekvenser | 1 050 | 1 050 | 0 |
| Patchopkoder inklusive slut | 209 | 286 | +77 |
| Patchoperander | 712 | 1 358 | +646 |
| Fördröjningstider | 62 | 62 | 0 |
| Sektionernas patchoffset och destination | 0 | 45 | +45 |
| Bas för röst och array | 0 | 75 | +75 |
| Hopptabell | 48 | 32 | −16 |
| Konstanter, kontrollord och arbetsdata | 40 | 106 | +66 |
| **Totalt** | **3 097** | **4 006** | **+909** |

- Originalets fem musiksektioner är i ordning notblock, sekvenser, opkoder, operander och delaytabell. De två datasektionerna innehåller hopptabell och konstanter inklusive slumpfrö. Båda delaytabellerna innehåller exakt samma 31 ord.
- Synthen har 3 960 byte i `.data`, däribland 21 fyrabytesliteraler och 8 byte för vm_tmp. Ytterligare 46 databyte ligger i `.text`. De utgörs av 16 relativa tvåbytesadresser, syn_scale, tre kontrollord och vm_one. De 15 sektionerna lagrar vardera två byte patchoffset, en byte destination, fyra byte röstbas och en byte arraybas.
- Antalet unika notblock ökar från 61 till 62. Importören översätter hålltecken till tom rad och lägger ett explicit notslut när en ton släpps. Originalblock 0 och 12 ger vardera två varianter som skiljer sig på första raden. En variant av block 0 sammanfaller med block 46. Netto tillkommer ett block.

## Var patchbytena går åt

Formatet visar varje operand i Synthen. B är basindex, A är adressindex, F är flaggor eller booleskt val, N är normaliserad parameter, I är heltalsparameter och C är antal minus ett. Varje bokstav är en byte utom R som är fyra byte Float32. En opkod på en byte tillkommer per anrop på båda sidor. Originalets operandbredd anges separat.

| Funktion | Antal 4k / Synthen | Bredd 4k | Format Synthen | Byte 4k | Byte Synthen | Skillnad |
|---|---:|---:|---|---:|---:|---:|
| FST | 31 / 31 | 3 | FA R AA | 124 | 279 | +155 |
| ENV | 20 / 20 | 5 | BFA R NNNNN | 120 | 260 | +140 |
| VCO | 24 / 24 | 7 | BFAF NNNNNN | 192 | 264 | +72 |
| DLL | 25 / 25 | 8 | BF NNN II NNN | 225 | 275 | +50 |
| PAN | 14 / 14 | 1 | ANAA | 28 | 70 | +42 |
| VCF | 20 / 20 | 3 | BFANN | 80 | 120 | +40 |
| OUT | 15 / 15 | 2 | BFNN | 45 | 75 | +30 |
| FOP | 40 / 31 | 1 | FA | 80 | 93 | +13 |
| FLD | 2 / 2 | 1 | BN | 4 | 6 | +2 |
| ACC | 2 / 2 | 1 | F | 4 | 4 | 0 |
| FSTG | 1 / 1 | 3 | – | 4 | 1 | −3 |
| STORE | 0 / 45 | – | A | 0 | 90 | +90 |
| LOAD | 0 / 17 | – | A | 0 | 34 | +34 |
| EXCHANGE | 0 / 10 | – | – | 0 | 10 | +10 |
| ACTIVE | 0 / 14 | – | C och 1–2 A | 0 | 48 | +48 |
| Slut | 15 / 15 | 0 | – | 15 | 15 | 0 |
| **Totalt** | **209 / 286** | | | **921** | **1 644** | **+723** |

De 1 358 operandbytena fördelas på 480 N, 312 A, 204 R (51 värden), 192 F, 106 B, 50 I och 14 C. FST och ENV står för samtliga Float32-operander. Originalets nio FOP XCH löses i grafen vid import. De tio EXCHANGE kommer från Synthens egen stackplan. De tre separata routingoperationerna kostar tillsammans 134 databyte. Se [§59](routing-59.md) för kostnaden när motsvarande arbete flyttar till nodrutinerna.

## Sex isolerade prov på patcharna

Ändringarna nedan bygger på de observerade värdena i just den här exporten. En generell kompilator behöver bevisa villkoren över alla instanser per definition. Behåll en rutin per definition och mät även förändrade hoppavstånd. Positivt i sista kolumnen är sparade byte.

| Lokalt prov | Ändring data | Ändring kod | Sparat netto |
|---|---:|---:|---:|
| FST, skala i en byte | −93 | +21 | 72 |
| FST, villkorlig sista adress | −20 | +1 | 19 |
| FOP, villkorlig adress | −26 | −1 | 27 |
| DLL, flagga i basindex | −25 | +2 | 23 |
| VCO, gemensam flaggbyte | −24 | +2 | 22 |
| ENV, index i Float32-tabell | −20 | +8 | 12 |
| **Kombination** | **−208** | **+33** | **175** |

1. Alla 31 FST-faktorer kan återges bitexakt som signerad byte delad med 64. Återanvänd spegeln med skala 1/128 via EDX och dubblera produkten med FADD före första lagring. Kräv exakt återgivning inklusive nollans tecken, tillräckligt exponentområde och ingen mellanavrundning. Kontrollera även NaN vid generalisering.
2. Sista FST-adressen behövs bara för flagga 4. Öka ESI en extra gång på den vägen. För FOP behövs adressen enbart vid fem LOADNOTE. Flytta även där ett steg till den gren som förbrukar operanden.
3. DLL:s största basindex är 126. Lägg flaggan i bit 7, maskera basen och testa den ursprungliga byten. VCO använder tre flaggbitar och kan lägga ett separat 0/1-värde i bit 3 före ett logiskt OR som enbart testas mot noll. Justera spegeloffsetar och steglängder.
4. De tjugo ENV-värdena har tio unika bitmönster. En indexbyte per anrop ersätter fyra byte. En tabell på 40 byte och åtta extra kodbyte för läsningen gör nettovinsten liten.

Patchströmmen krymper till 1 396 byte. ENV-tabellen tillkommer utanför strömmen. Detta förklarar skillnaden mellan 248 färre strömbyte och 208 färre databyte.

## Separat försök med sekvens och notblock

Sekvensen och notblocken tar nästan lika stor plats hos båda syntarna. Den här mätningen visar vad som händer om spelaren själv expanderar data vid renderingsstart. Den räknas separat från ändringarna i patchformatet.

| Spelare | Kod | Data | Totalt | Sparat mot §64 |
|---|---:|---:|---:|---:|
| Original 4klang | 1 434 | 3 097 | 4 531 | – |
| Synthen §64 | 2 864 | 4 006 | 6 870 | 0 |
| Sex patchändringar | 2 897 | 3 798 | 6 695 | 175 |
| Enbart RLE | 2 898 | 2 970 | 5 868 | 1 002 |
| Enbart LZ | 2 915 | 2 435 | 5 350 | 1 520 |
| Patchändringar och LZ | 2 948 | 2 227 | 5 175 | 1 695 |

Sammanfoga först sekvensen och sedan notblocken, totalt 2 042 byte. Alla värden är under 128. Lagra enskilda värden ordagrant. Välj kortaste kodning med dynamisk programmering bakifrån över alla möjliga längder. Varje referens kostar två byte.

- RLE använder hög bit och sju bitar antal (3–127), följt av värdet. Resultatet blir 1 006 byte och 34 extra kodbyte.
- LZ använder hög bit, fyra bitar längd minus tre och elva bitar bakåtavstånd, högsta byte först. Längden är 3–18, avståndet 1–2 047. Tillåt överlappande kopiering framåt. Resultatet blir 471 byte och 51 extra kodbyte.
- Expandera till 2 042 extra byte i BSS direkt efter nollställning före normalisering. Kontrollera återläsning byte för byte. Spelaren litar på strömmen som exportern byggt. Formatet behöver en reservväg för låtar med större symbolvärden.

Även originalets motsvarande 2 026 byte blir små med samma metod, 952 med RLE eller 464 med LZ. Det är en jämförelse av strömmarna. Ingen ny 4klang-spelare byggdes för dem. De 644 byte som återstår mellan kombinationen och oförändrad 4klang är därför en asymmetrisk jämförelse. Ingen slutsats om Crinkler-storlek kan dras.

## Kontroll och prioritering

Utgå från originalets 4klang.asm och 4klang.inc med USE_SECTIONS och samma lokala §62-import som i §64 med `stack-compact-relative-frequency`. Assemblera med `nasm -Werror -w-label-orphan -f win32 FIL.asm -l FIL.lst -o FIL.obj`. Använd COFF-sektioner och symbolavstånd. Räkna opkoderna i originalets tredje musiksektion och använd NASM-listningens aktiva makroexpansioner för bredderna. I Synthen räknas varje db OP_ i patches_data och efterföljande operandbyte fram till nästa post. Kontrollera tabellerna mot objektens totala storlek enligt §60.

De enskilda patchreglerna mättes för storlek. Patchkombinationen, RLE, LZ och patchkombinationen med LZ gav alla bitidentisk stereo mot §64 via `tests/support/render.asm` med TIME_RENDER och SINGLE_RENDER. Hoppa över 24 tidtagningsbyte och jämför SHA-256 för 47 747 368 PCM-byte. Ingen manuell lyssning eller tidsmätning av avkodningen.

Prioritera kortare patchar för att minska skillnaden i råformat. En separat valbar LZ-kandidat är intressant för minsta fristående objekt om kostnaden i BSS accepteras. Behåll råformatet som jämförelse och kontrollera fler låtar innan ett automatiskt storleksval införs.
