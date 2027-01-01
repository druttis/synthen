# Storleksgranskning av Win32-exporten

## Underlag

Fluxerator-shared.json, 44 100 Hz, 5 968 421 stereoramar, OFF 255.
Låten är ett lokalt jämförelseunderlag. Ordinarie tester bygger egna patchar.
Mätningen använder NASM 3.02, win32, tools/play.asm, Crinkler 3.0b och x86-bibliotek
ur Windows SDK. Kör med `--pack-exe Fluxerator/Fluxerator-shared.json song.exe --outline --optimize-calls --size-budget 24` och ange Crinkler med `--crinkler`.
Vinnarna använder FAST med HASHSIZE 64, ORDERTRIES 1000 och HASHTRIES 1.
Maskinkod och initierade data avser låtobjektet utan värd och BSS.
EXE avser hela spelaren. Varje sökning får välja egen layout.

| Sökning | Maskinkod | Data | EXE |
|---|---:|---:|---:|
| Före, §113 | 2675 | 3750 | 3532 |
| Projektheltal och boolesk byte | 2561 | 3738 | 3519 |
| Även direkta f32-test | 2525 | 3738 | 3496 |

Den tidigare vinnaren packades om till samma storlek. Båda nya sökningarna
byggde 172 varianter utan byggfel och helrenderade referensen och vinnaren
enligt §94. Övriga 170 ljudtestades inte. Vinnaren
`vm-math-legacy-slot-fsto-x87-copy-11-dec-inline-ret+data-FAST-64-1000`
återbyggdes med /Crinkler tillskriver patchströmmen cirka 924 byte, notpoolen 163 och
sekvenserna 147. I koden står DLL för cirka 276, sequencerns seq_render
för 261, VCO för 211 och ENV för 122. Värden för lokala etiketter har
summerats under respektive rutin. Uppskattningarna är beroende av
omgivande byte och anger inte hur mycket en borttagning sparar.

Patchströmmen innehåller 286 opkodsbyte och 1160 operandbyte. DLL står för
250 operandbyte, VCO 240, ENV 180 och FST 155. I alla 25 DLL-instanser
motsvarar flaggan i byte 1 den lägsta biten i byte 5, räknat från noll.
Paret är (1, 1) eller (0, 8). Två tillfälliga ASM-prov delade fält
och flyttade efterföljande adresser. Att behålla det gemensamma värdet
på den tidiga platsen gav 3499 byte och på den sena 3500 byte, trots att
strömmen minskade till 1421 byte i båda fallen. Proven mätte enbart
storlek och ingår inte i exportern.

Nästa mätning bör separera minnesadresser från syntparametrar och räkna
vilka adresser som kan härledas ur nodernas ordning. Jämför varje förenkling
med nuvarande ström efter packning, inklusive eventuell avkodningskod. till byteidentisk EXE. Samma layout som vann i
§113 gav nu 3498 byte. Skillnaden till tidigare uppmätta 2463 byte för
4klang är 1033 byte. Ingen jämförelse av bitidentiskt ljud gjordes.

Packningen kördes med opt-level 0 för själva Rust-paketet. Ordinarie
release gav identisk snabbexport av låten och startpatchen.

## Vad exportern gjorde i onödan

* En 32-bitars projektvariabel multiplicerades med 16007 via x87, en
  64-bitars temporär och en omladdning för att få de låga 32 bitarna.
  `imul` följt av `mov` gör samma omslag. Det gäller även i delade
  nodrutiner om adress och typ är gemensamma för alla instanser.
* Ett villkor med en heltalsbyte och två ramflaggor gick via stacken
  och `vm_truth`. Vid ELLER följt av nolltest räcker det att kombinera
  byten med flaggornas resultat. Ett numeriskt resultat måste normaliseras.
* Vid ett direkt nolltest av ett lagrat f32-värde kan en dubblering i
  heltalsregistret kasta bort teckenbiten. Både +0 och −0 blir då noll.
  Efter samma förenkling av ELLER med en ramflagga försvann de fem
  återstående anropen och hjälprutinen ur det assemblerade låtobjektet.
  Beräknade x87-värden kan vara mindre än minsta f32 och testas på stacken.
* I separata styrprov kunde en läsning av `$value` kräva velocity-data i
  notspår. Oanvända ljud- och aktivitetsutgångar i Value kunde också hålla
  andra spår vid liv. Last Voice, delade patchar, publika signaler och
  slumpsekvensen sätter gränser för vad som kan tas bort. Fluxerator har
  inga Value-spår och får ingen storleksvinst av den ändringen.

## Var byten ligger

REPORT
