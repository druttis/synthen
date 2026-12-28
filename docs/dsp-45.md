# Fas 45 – Operationsgränser i DSP-exporten

## 45.1 – Kostnaden i referensen

Utgångspunkt är [fas 44](dsp-44.md) för ordinarie Fluxerator.json och [fas 43](crinkler-43.md) för Beacon. Jämförelsen gäller samma färdiga arrangemang, opkodnummer, patchströmmar, värd och x87-precision inom varje låt.

I Crinklers /REPORT för Fluxerator kostar de 33 nodrutinerna och tio delade kernel-rutinerna tillsammans 2 891,64 packade byte av kodens 3 935,62. Opackat omfattar de 9 378 byte. Mät från node_0 till slutet av kernel_9. Tilldela lokala etiketter, tail_, exit_ och resume_ till föregående nod. Läs skillnaden mellan intervallgränser i rapportens sizefill och dela med 2 048. Kostnaden gäller denna placering och historik. Den är inte lika med besparingen om man tar bort blocket.

| Familj, utan separata kernel-rutiner | Kod, B | Packad kod, B | Instanser i patchströmmen |
|---|---:|---:|---:|
| ENV | 2 917 | 724,58 | 20 |
| VCO | 1 662 | 539,92 | 24 |
| DLL | 1 199 | 489,49 | 25 |
| VCF | 915 | 268,16 | 20 |

Koppla definitionerna OP_4K_ via OP_NODE_ och node_table till respektive rutin. Räkna db i patches_data efter omnumrering. ENV_MAIN är störst med 474,80 packade byte. Därefter följer DLL_1X8 med 203,72 och DLL_9X8 med 183,03. Ett statiskt anropsställe kan köras många gånger eller hoppas över när rösten är inaktiv.

Tidigare försök i §23–24 delar instruktioner, parameterströmmar och typiska filter- och delayblock. §35 delar signalstackens operationer. §42–44 delar slutna kodblock, väljer opkodnummer och återanvänder arbetsbaser och räknade loopar. Dessa lösningar finns som jämförelseunderlag. Den valda referensen använder bara den kombination som vann för respektive låt.

**Hypotes.** ENV har 36 min/max-ställen och 69 skrivningar till avrundningsordet. Genom att göra avrundad aritmetik följd av en gränsoperation till ett enda anrop kan flera jämförelser, lokala hopp och laddningar av avrundningsordet delas utan nya parametrar. Kostnaden för relativa anropsadresser kan däremot överstiga vinsten om de tidigare sekvenserna redan är lätta att förutsäga.

## 45.2 – Tre representationer

[Prototypen](../src/stack/operations.rs) bygger först en katalog av typade stackuttryck. Den omfattar min och max var för sig och kombinationerna med föregående Float32-addition, subtraktion, multiplikation eller division. Samma uttryck sänks till referenskod och alternativa rutiner med Synthens x87-generator. För att hålla resten av spelaren identisk placeras ett alternativ endast där den genererade referensen exakt matchar den sparade ASM-koden. Prototypen kompilerar därmed om avgränsade beräkningar. Den bygger inte om låtens hela IR från JSON.

| Variant | Operationsgräns | Fluxerator, anrop / rutiner | Beacon, anrop / rutiner |
|---|---|---:|---:|
| base | Direktkod i befintliga noder | 0 / 0 | 0 / 0 |
| small | Separat anrop för varje aritmetik- och gränsoperation | 78 / 4 | 2 / 2 |
| fused | Ett anrop för aritmetik med efterföljande gräns eller en fristående gräns | 40 / 4 | 1 / 1 |
| mixed | Delning vid minst tre förekomster av samma uttryck, annars direktkod | 36 / 2 | 0 / 0 |

Antalen avser tillkommande statiska CALL och unika hjälprutiner. I Fluxerator består de 36 vanligaste ställena av tolv additioner med min och 24 subtraktioner med max. Två additioner med max och två fristående min ligger kvar i mixed. Beacons enda träff är division med min. Där sammanfaller mixed med basen och byggs bara en gång.

## 45.3 – Kontrakt och gränsfall

* Fristående min/max läser vänster operand i ST1 och höger i ST0. De lämnar ett värde i ST0. Jämförelseordning, val vid lika värden, tecken på noll och hantering av NaN följer ordinarie emitter.
* Aritmetik tar två värden och lämnar ett. Den sparar och återläser resultatet som Float32 vid EBX. Den sammansatta formen tar tre värden med gränsen i ST2 och beräknar min eller max av gränsen och det avrundade resultatet. Den lämnar ett värde. Inget alternativ behöver fler x87-platser än motsvarande direktkod.
* CALL använder en fyrabytes returadress på CPU-stacken. RET fortsätter vid nästa instruktion. Inga nya opkodtabeller, tillståndsadresser eller parameterströmmar behövs. Noden laddar parametrarna som tidigare. Rutinernas aritmetik och jämförelser har samma effekter på flaggor och avrundningsord som direktkoden.
* Heltalsaritmetik, andra precisioner utan avrundningspar, okända sekvenser och inkommande hopp till de lokala jämförelseetiketterna får ingen motsvarande sammanslagning. Läsning och skrivning av tillstånd samt anrop med sidoeffekter förblir på sin ursprungliga sida om operationsgränsen.
* [Win32-provet](../tests/operation_trials.rs) kontrollerar avrundning under, på och över ett halvt ULP med en direkt efterföljande subtraktion, signerade nollor, NaN på båda sidor och växling mellan delad rutin och direktkod. Granskaren expanderade också alla nya anrop och återfick basens instruktioner efter normalisering av lokala etikettnummer.

## 45.4 – Jämförelse

NASM 3.02, Crinkler 3.0b med /COMPMODE:INSTANT /HASHTRIES:1 /HASHSIZE:4, Windows SDK 10.0.26100.0 och samma uppspelningsvärd per låt. Tabellen visar råa sektionsstorlekar från länkningsloggen, packad kod och data från /REPORT samt den kompletta EXE-filen. BSS avser hela spelarens oinitierade minne inklusive ljudbuffert och utfyllnad. Inget alternativ inför nya DSP-minnesplatser.

| Fluxerator | Kod, B | Data, B | BSS, B | Packad kod, B | Packade data, B | EXE, B | Tid 1 / 2, s |
|---|---:|---:|---:|---:|---:|---:|---:|
| base | 10 756 | 4 856 | 53 267 499 | 3 935,62 | 2 148,85 | 6 432 | 137,541 / 151,866 |
| small | 10 424 | 4 856 | 53 267 831 | 4 127,31 | 2 148,85 | 6 623 | 143,772 / 126,888 |
| fused | 10 262 | 4 854 | 53 267 995 | 4 006,77 | 2 148,70 | 6 503 | 151,920 / 92,900 |
| mixed | 10 272 | 4 856 | 53 267 983 | 3 997,14 | 2 148,85 | 6 494 | 89,224 / 99,380 |

Fluxerators bas är byteidentisk med fas 44 (EXE SHA256 713404C82DAC99408710BCB2E074FCAF635929B2305B4C14EC0B7C49A20F4EC8). Samtliga renderingar matchade de 47 747 368 PCM-byten från den sparade Synthen-referensen. Mätningarna använder separata processer i serie med QueryPerformanceCounter runt synthen_render och en fullständig rendering per process. Ett första basprov på 165,780 s överlappade kompilering och ersattes med ett nytt efter försöksserien. Spridningen är stor och underlaget räcker inte för att avgöra vilken variant som är snabbast.

| Beacon | Kod, B | Data, B | BSS, B | Packad kod, B | Packade data, B | EXE, B | Tid 1 / 2, s |
|---|---:|---:|---:|---:|---:|---:|---:|
| base och mixed | 1 584 | 1 442 | 23 102 978 | 1 066,13 | 490,55 | 1 892 | 1,608 / 2,404 |
| small | 1 596 | 1 442 | 23 102 966 | 1 072,22 | 490,55 | 1 898 | 2,397 / 1,850 |
| fused | 1 590 | 1 440 | 23 102 974 | 1 068,93 | 490,46 | 1 895 | 2,233 / 2,419 |

Samtliga Beacon-renderingar matchade alla 23 040 000 PCM-byte i referensen. Ljudkontrollen avser genererad ASM i Win32-testvärden, utan manuell uppspelning genom WinMM.

### Anrop under rendering

En separat instrumenterad körning av fused för Fluxerator räknade inträden vid varje node_, kernel_ och op45_-etikett. Infoga PUSHFD, INC av en egen nollställd dword i BSS och POPFD vid varje rutinstart. Läs ut räknarna efter seq_render och jämför hela ljudbufferten med den orörda referensen. PCM var identisk. Den instrumenterade spelaren ingår varken i storleks- eller tidsjämförelsen.

| Rutin eller beräkning | Statiskt antal | Uppmätta anrop |
|---|---:|---:|
| ENV_MAIN, node_1 | 12 instanser | 64 319 689 |
| DLL_1X8, node_59 | 1 instans | 5 968 421 |
| kernel_0 | 8 anropsställen | 47 747 368 |
| Addition och min | 12 anropsställen | 3 396 411 |
| Subtraktion och max | 24 anropsställen | 103 129 966 |
| Addition och max | 2 anropsställen | 11 280 316 |
| Fristående min | 2 anropsställen | 11 280 316 |

### Beslut

Behåll båda baserna. I Fluxerator minskade fused den opackade koden med 494 byte men ökade den packade koden med 71,15 byte. Mixed blev minst bland försöken och förlorade ändå med 62 byte. I Beacon fanns inget andra ställe som kunde dela samma beräkning. Underlaget visar att just dessa operationsgränser med direkta CALL inte räcker. Det avgör inte om en annan representation med implicit dispatch kan vinna. Till 4 096 byte återstår 2 336 byte och till originalets historiska 2 603 återstår 3 829 byte.

### Upprepa försöket

Kör från projektroten på Windows med Python, Rust, NASM, Windows SDK x86 och Crinkler. Ange en ny katalog per låt och sätt $crinkler till sökvägen för Crinkler.exe. Använd bara betrodd ASM eftersom testvärden kör den genererade maskinkoden. De lokala låtarna krävs enbart för låtmätningarna.

~~~powershell
cargo test --release
cargo test --release --test operation_trials -- --ignored
python tools/compare-dsp45.py Fluxerator/Fluxerator-44.asm target/flux45 $crinkler
python tools/compare-dsp45.py Beacon/Beacon-43.asm target/beacon45 $crinkler
~~~

Skriptet bygger alla unika filer och mäter två kompletta renderingar per fil. Det rapporterar den minsta verifierade EXE-filen och lämnar originalet orört. Beacon kördes direkt med skriptet. Fluxerator byggdes och mättes i separata steg med samma verktyg och flaggor. Kontrollgenereringen från den slutliga typade katalogen gav identiska ASM-filer för alla fyra uppmätta varianter.
