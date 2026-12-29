# Kompakta nodoperander i Synthen

[Förstudien](operandanalys-50.md) utgick från en enskild ASM-fil. Nu kan Minsta ASM och Minsta EXE generera motsvarande alternativ direkt från projektfilen. F6 och CLI delar kod. Snabb ASM, projektformat, redigerarens motor och låtens DSP är oförändrade.

## Vad kompilatorn kan bevisa

* En privat tilldelning av en konstant kan försvinna om en senare skrivning ersätter värdet innan det läses. Vid två likadana typer av literaler kan den sista ersätta den första på plats. Analysen stannar vid bland annat hopp, hoppmål och loopgränser. Det ger fler instanser samma instruktionsföljd.
* Alla instanser i en rutin måste kunna återskapa exakt samma Float32-bitar för att en kolumn ska få lagras som byte. Kodgeneratorn prövar normalisering, absolutbelopp, förskjutning, komplement och skalade potenser. Den delar lika byte och avrundar vid behov före nästa operation. Ett heltal med två möjliga värden kan återanvända en befintlig väljare om den skiljer värdena åt på varje rad.
* Hela heltalsuttryck för uppslag i en uint16-tabell och för intervallkontroll kan köras direkt i register. Summan slår runt vid 32 bitar. En osignerad gränskontroll avvisar även negativa index. Hopp in i uttrycket hindrar omskrivning.
* För likadana grupper av lokala arrayer läser spelaren startpositionen på nytt vid varje sektionsanrop. Varje grupp flyttar basen ett fast antal 32-bitarsord. Index kontrolleras inom respektive array före adressberäkningen. Alla patchar måste uppfylla villkoren, inklusive fullständig användning, samma ordning, längder och typer samt sammanhängande lagring. Vid osäkerhet behålls vanlig adressering.

## Sökning

Ordinarie sökning körs först. Därefter provas unika Float32-kandidater med kompakta operander i tre opkodordningar och tillämpliga varianter av konstantpoolen. Endast minsta lyckade grundbygget i denna grupp går vidare till högst åtta extra länkningar. För varje tillämplig sektionslayout provas FAST 64 1000 och SLOW 64 0. Alla deltar i samma storleksordnade ljudkontroll. En lika stor ny kandidat har lägre prioritet än en tidigare lösning.

## Resultat från projektfil

Mätningen använde `--pack-exe` med `--size-budget 0`, utan inlining eller outlining, med NASM 3.02, Windows SDK 10.0.26100.0 och Crinkler 3.0b. Lokala låtar och exporter ingår inte i Git.

| Fluxerator | Byte per DLL | Operander för 25 DLL | Patchström | Kod | Data | EXE |
|---|---:|---:|---:|---:|---:|---:|
| §49, tidigare vinnare | 32 | 800 | 2 069 | 12 634 | 5 122 | 5 587 |
| §50, handjusterad ASM | 11 | 275 | 1 544 | 11 996 | 3 936 | 5 142 |
| §51, automatisk export | 11 | 275 | 1 433 | 11 924 | 3 920 | 5 142 |

Kod och data är Crinklers storlekar före komprimering. Patchströmmen inkluderar opkoder. De 25 delayanropen sparar 525 operandbyte. Övriga delar av strömmen sparar ytterligare 111 byte. Steget mellan arraygrupper blev 59 700 ord för detta projekt.

Vinnaren för `Fluxerator-49.json` blev `operands-frequency+both-FAST-64-1000`. Det sparar 445 byte (8,0 %) mot §49. Det återstår 1 046 byte till 4 KiB. Samma storlek som i §50 nåddes med en annan länkning. Med §50:s inställning `both SLOW 64 0` blev samma automatiska grundbygge 5 168 byte. För `Beacon.json` vann det tidigare alternativet `dsp-swap-kernels+both-FAST-64-1000` på oförändrade 1 831 byte.

| Projekt | Byggen | Byggtid | PCM-kontroll | Packning totalt |
|---|---:|---:|---:|---:|
| Fluxerator | 140 | 387,9 s | 249,1 s | 637,1 s |
| Beacon | 58 | 139,0 s | 7,2 s | 146,3 s |

Tiderna är packarens mätningar med andra jobb igång. De ska inte användas för att jämföra spelarens hastighet. Fluxerator fick nio nya grundbyggen och åtta extra länkningar utöver de 123 tidigare byggena. Båda låtarna krävde två renderingar var. Inga byggen misslyckades och ingen ljudkontroll underkändes.

Båda vinnarna gav bitidentisk stereo-PCM mot respektive Float32-referens. Fluxerators 47 747 368 PCM-byte stämde även med §49 (SHA-256 `0e3af667675b3b48617a0a7115667ec682b0a22d4f5a93475751995594ad70ad`). Jämförelsen gäller Synthen-versionen av låten. Snabb ASM för Fluxerator var byteidentisk med §49. Återbygge med `tools/build-song.ps1` gav byteidentiska EXE-filer för båda låtarna. Ingen manuell WinMM-uppspelning gjordes.
