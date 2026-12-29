# Stacklänkar i instrument

## Varför instrumenten tappade länkarna

I [fas 56](signalgrenar-56.md) hade Fluxerators fjorton instrumentpatchar tillsammans noll stacklänkar. FX-patchen hade en. I ett instrument läser FSTG ibland samma signal som den efterföljande multiplikationen i FOP alltid använder. Tidigare räckte en enda sådan villkorlig läsning för att låsa signalen till minnet. När kompilatorn skulle förena anropen till en gemensam FOP-rutin behövde därför även de andra multiplikationerna läsa den ingången ur minnet.

I Float32 får en sådan mellanläsare nu kopiera signalen från rätt djup med `fld stN`. Om grenen hoppas över ligger originalet ändå kvar på samma plats. Producenten och den sista läsningen måste vara säkra på alla vägar som planeras tillsammans. Vid återkoppling, osäker slutläsning eller risk för för hög stack används minne. Extended behåller den tidigare regeln.

### Följ planeringen

Sätt miljövariabeln `SYNTHEN_STACK_REPORT=1` vid export. Rapporten går till standardfel. En körning med `synthen --export-asm SONG.json song.asm` visar en serie per prövad minneslayout. Första raden i serien räknar länkar per patch före samordning. Varje konflikt visar definition, instruktionsposition i den avkodade noden, lokalt val och antal anrop. Sista raden utan efterföljande konflikter visar den gemensamma planen.

| Fluxerator | Instrument | FX | Totalt |
|---|---:|---:|---:|
| Slutlig plan §56 | 0 | 1 | 1 |
| Lokala planer §57 | 44 | 1 | 45 |
| Gemensam plan §57 | 17 | 1 | 18 |

Alla 17 multiplikationer kan nu ta sin första operand från stacken. Andra läsningar kräver fortfarande olika instruktioner. I additionsgrenen kan sex anrop förbruka första operanden från stacken medan två behöver en minnesläsning. För den andra operanden i multiplikationsgrenen skulle tre anrop behöva byta plats på stackvärden medan fjorton behöver minne. Dessa läsningar går via minnet i den gemensamma rutinen.

## Vad stacktransporten kostar

En producent kan ibland lämna resultatet på stacken och ibland behöva skriva till minnet. Den tidigare kodningen reserverar då ett ord för att rymma alla 256 adresser och ett extra värde för stacken. I ett första försök med enbart den nya kopieringen ökade snabbexportens patchdata från 2 576 till 2 717 byte.

När ett befintligt bitfält har plats används nu en ledig bit för valet. Den ordinarie adressen kan då vara fast, relativ eller delad med en annan gren. Vid fullt bitfält finns den breda kodningen kvar. Index till hopptabeller får inga extra bitar. Om det finns ytterligare en ledig bit kan den välja mellan två korta relativa adresser. Försöket kräver minst nio olika basadresser så att även identiska patchströmmar som delas bara räknas en gång per bas. Den extra koden ska rymmas inom de sparade adressbyten.

En separat mätning som behöll blandade utgångar hos producenten vid omplacering av minnesplatser gav identiska ASM-filer i alla 99 varianter. Den prövningen togs bort.

Två baklängespass identifierar olästa konstantskrivningar. Det första hittar läsningar som kan behöva föregående sample. Det andra tar hänsyn till dessa när det prövar om en skrivning kan strykas. Alla anrop måste tillåta borttagningen. Det eliminerar bland annat den inledande nollställningen av FOP:s andra utgång. När utgången används skrivs den över före läsningen. ACTIVE, Global och beräkningar med sidoeffekter är skyddade.

## Storlek utan Crinkler

Samma lokala filer och [mätmetod som i fas 56](signalgrenar-56.md). Kör `synthen --export-variants SONG.json DIR --byte-pool --opcode-orders` för Fluxerator och utelämna `--byte-pool` för Beacon. NASM Win32 utan uppspelningsvärd. NDISASM räknar instruktioner. Data inkluderar konstanter och tabeller i kodsektionen samt patchdata. BSS ingår inte i totalen.

### Fluxerator

| Variant | Instruktioner | Kod | Data | Totalt | Patchdata | BSS | Länkar |
|---|---:|---:|---:|---:|---:|---:|---:|
| Original 4klang | 548 | 1 434 | 3 097 | 4 531 | – | 271 466 084 | – |
| §56 operands-relative-frequency | 1 294 | 3 785 | 3 984 | 7 769 | 1 628 | 5 981 656 | 1 |
| §57 snabbexport | 1 303 | 3 746 | 5 578 | 9 324 | 2 545 | 5 985 380 | 18 |
| §57 operands-frequency | 1 296 | 3 826 | 3 979 | 7 805 | 1 597 | 5 981 532 | 18 |
| §57 operands-relative-frequency | 1 301 | 3 795 | 3 953 | **7 748** | 1 597 | 5 981 532 | 18 |
| §57 operands-split-relative-frequency | 1 306 | 3 814 | 3 958 | 7 772 | 1 602 | 5 980 736 | 18 |

Den relativa varianten får 10 byte mer kod och 31 byte mindre data. Nettovinsten är 21 byte. Till originalet återstår 2 361 byte kod och 856 byte data, sammanlagt 3 217 byte.

| Rutin | Kodbyte inkl. RET §56 → §57 | Operandbyte per anrop §56 → §57 |
|---|---:|---:|
| VCO | 676 → 697 | 10 → 10 |
| FOP | 176 → 178 | 5 → 4 |
| OUT | 288 → 279 | 4 → 4 |
| FSTG | 28 → 27 | 0 → 0 |

FOP sparar en byte i vart och ett av 31 anrop. I VCO används bitar i det befintliga fältet för att lämna resultatet på stacken eller skriva till arbetsbasen plus 8 eller 16 byte. Med separat adressbyte blev jämförelsevarianten 7 765 byte. Adressvalet kostar ytterligare 7 byte kod och sparar 24 byte data jämfört med det försöket.

### Beacon

| Variant | Instruktioner | Kod | Data | Totalt | Patchdata | BSS | Länkar |
|---|---:|---:|---:|---:|---:|---:|---:|
| Snabbexport | 430 | 1 316 | 1 397 | 2 713 | 119 | 480 | 5 |
| specialized-relative | 435 | 1 305 | 1 381 | **2 686** | 119 | 480 | 5 |
| specialized-split-relative | 440 | 1 324 | 1 368 | 2 692 | 115 | 480 | 5 |

Storlekarna och de fem stacklänkarna är oförändrade mot §56.

## Verifiering

NASM med `-Werror -w-label-orphan -f win32` accepterade alla 75 varianter av Fluxerator och 24 av Beacon. Samtliga behöll elva respektive sex nodrutiner utan instansspecifika kodsvansar. Samtliga hade 18 respektive 5 stacklänkar. Diagnostik på och av gav identisk snabbexport av Fluxerator.

Kör `cargo test --release --test instrument_links -- --include-ignored` på Windows med NASM, rust-lld och x86-biblioteken i Windows SDK. Proven omfattar bland annat en villkorlig mellanläsning, en villkorlig slutläsning, återkoppling och samma producent med olika destinationer i båda instansordningarna.

Full rendering med `tests/support/render.asm`, `-DTIME_RENDER` och `-DSINGLE_RENDER` gav bitidentisk stereo mot §56 för snabbexporten och båda relativa varianterna av vardera låten. Alla 47 747 368 PCM-byte för Fluxerator och 23 040 000 för Beacon jämfördes. Ingen manuell lyssning gjordes.
