# Varför 25 noder behöver 800 operandbyte

Förstudien gäller Synthens [export i §49](4klang.md). Inga ändringar i låtens DSP, filformat, ordinarie exportör eller packarens kandidater ingår. Alla försök använder samma låt och samma färdiga ASM som utgångspunkt. De beskriver vad en framtida kompilator skulle kunna göra när villkoren kan bevisas.

## Var byten hamnar

I patchströmmen följs varje `OP_4K_DLL` av exakt 32 byte. Det ger 800 byte för 25 instanser, plus 25 opkodbyte. I referensens `node_9` förbrukar den gemensamma inledningen 14 byte. En väljare tar en byte. Båda fortsättningarna förbrukar 17 byte var, varav bara en läses per anrop. Tabellen anger nollbaserade positioner i operandraden.

| Position | Innehåll | Byte per anrop | Totalt |
|---|---|---:|---:|
| 2–5, 6–9, 10–13 | Dry, LFO-steg och modulationsdjup i Float32 | 12 | 300 |
| 19–24 | Dämpning och dess komplement, ett Float32 och ett normaliserat värde samt en arrayreferens | 6 | 150 |
| 26–29 | Kvadrerad ingångsnivå i Float32 | 4 | 100 |
| 30 | Återkoppling | 1 | 25 |
| 14, 16 | Valet mellan en och åtta tappar samt tabellindex | 2 | 50 |
| 0, 15 | Två arbetsbaser | 2 | 50 |
| 1, 25, 31 | Insignal två gånger och utgång | 3 | 75 |
| 17, 18 | Arrayreferenser till skrivindex och buffert | 2 | 50 |
| **Summa** | | **32** | **800** |

Uppdelat efter lagring är det 500 byte Float32, 75 byte övriga reglagevärden, 25 byte väljare och 200 byte adresser. De 31 delade fördröjningslängderna ligger redan separat i 62 byte. De ingår inte i de 800.

[Konstantvikningen](../src/stack/fold.rs) räknar ut uttryck före koddelning. [x87-generatorn](../src/stack/x87.rs) jämför sedan instanserna kolumnvis. En normaliserad kolumn måste kunna återges exakt som ett signerat byte delat med 128. Ett enda +1 gör att hela kolumnen kan behöva fyra byte per värde. Tre instanser har fullt dry-värde. Sex har full dämpning och två har noll dämpning. Därför hamnar Float32-delen i olika positioner för de två fortsättningarna.

[Delningen](../src/stack/nodes/sharing.rs) startar en ny uppsättning operander för varje koddel. Därför återkommer samma ingång i position 1 och 25. Den andra arbetsbasen är alltid den första plus tolv ord. Av de tre arrayreferenserna räcker den första, eftersom de andra alltid ligger en och två poster senare.

## Prover på mätkopior

1. **Adresser.** Använd samma insignal två gånger, härled andra arbetsbasen och adressera tre intilliggande arrayposter relativt en gemensam post. Kontrollera skillnaderna för samtliga instanser.
2. **Normalisering.** Lagra dry och dämpning i intervallet −128…0 med 128 som förskjutning. Återställ värdet genom att addera 1 efter normalisering. Dämpningens komplement är absolutbeloppet före additionen. Det ger även positiv noll vid full dämpning.
3. **Potenser.** Lagra grundvärdet och återbilda kvadraten, fjärdepotensen delad med 1 024 respektive fjärdepotensen multiplicerad med 1 024. Bevara Float32-avrundningen före nästa operation. Verifiera varje värdes bitmönster innan bytekodningen accepteras. Avstå vid avvikelse.
4. **Gemensam loop.** En av fortsättningarna skriver först en standardgräns och skriver sedan om den före läsning. Slå ihop dem genom att välja rätt gräns direkt, lagra antalet tappar i väljarens byte och avsluta efter det antalet. De överhoppade iterationerna saknar sidoeffekter. Behåll indexkontroller, separat tillstånd och ordningen i ljudberäkningen.
5. **Arraylayout.** Alla anrop i varje patch använder samma grupp av tre arrayer, i stigande ordning med exakt 59 700 ord mellan grupperna. Ladda en startposition per sektion, använd konstanta längder och relativa adresser och öka basen efter varje anrop. Återställ basen vid varje ny patchkörning. Detta ersätter 72 beskrivningar à 9 byte, 15 tvåbytesbaser blir 15 enbytesbaser och en referens per anrop försvinner. Två patchar delar redan samma layout. Kontrollera även att varje minnesåtkomst har känd typ och att inget annat behöver registret eller tabellen.
6. **Heltalsväg.** Använd heltalsregister för tabellindex, osignerad ordläsning, gränser och multiplikation av tappindex med steg. Bevara ogiltiga läsningar som noll och hoppa över ogiltiga tappar. Det kräver bevis att mellanvärden som inte längre skrivs saknar senare läsare. Ingen ändring av flyttalsberäkningarna.

De första fyra stegen ger 12 byte per anrop. Med stegad arraybas återstår elva. Åtta byte motsvarar de ursprungliga reglagen och tre anger arbetsbas, ingång och utgång. Samtliga reglageuppsättningar har kontrollerats mot projektfilen.

## Mätning

Basen är sparad ASM från §49 med `compact-byte+both-SLOW-64-0`. Varje mätkopia byggdes med NASM 3.02, tools/play.asm, Windows SDK 10.0.26100.0 och Crinkler 3.0b med samma sektioner och `/COMPMODE:SLOW /HASHTRIES:1 /HASHSIZE:64 /ORDERTRIES:0`. Referensens EXE blev byteidentisk med den tidigare vinnaren. Kod och data nedan är Crinklers länkade storlekar före komprimering, inklusive effekter av justering. Operandkolumnen räknar bara DLL-anropens data.

| Försök | Byte per anrop | Operander | Kod | Data | EXE |
|---|---:|---:|---:|---:|---:|
| Referens | 32 | 800 | 12 634 | 5 122 | 5 587 |
| Adresser | 28 | 700 | 12 656 | 5 024 | 5 569 |
| Normalisering | 25 | 625 | 12 682 | 4 946 | 5 585 |
| Adresser och normalisering | 21 | 525 | 12 704 | 4 848 | 5 511 |
| Normalisering och potenser | 16 | 400 | 12 762 | 4 722 | 5 488 |
| Adresser och gemensam loop med dämpningens komplement beräknat i spelaren | 27 | 675 | 12 010 | 4 998 | 5 463 |
| Steg 1–4 | 12 | 300 | 12 116 | 4 624 | 5 347 |
| Steg 1–5 | 11 | 275 | 12 062 | 3 934 | 5 147 |
| Steg 1–6 | 11 | 275 | 11 996 | 3 936 | 5 142 |

I sista försöket ligger arbetsbas, ingång, dry, hastighet, djup, antal, tabellindex, dämpning, ingångsnivå, återkoppling och utgång i den ordningen. Hela patchströmmen krympte från 2 069 till 1 544 byte. Arraylayouten ligger utanför den. Vinsten på 200 packade byte mellan steg 4 och 5 kommer från kombinationen av enklare adressering, mindre tabeller och kortare operandrader. Heltalsvägen sparade ytterligare fem byte i denna kombination.

## Ljudkontroll

Steg 1–4 och 1–6 gav samma 47 747 368 PCM-byte som §49 med Win32-testvärdens kontroll av minnesgränser, anropskonvention och upprepad rendering. För steg 1–6 kontrollerades också hela ljudet med testvärden packad med samma Crinkler-inställningar. Samtliga tre PCM-filer har SHA-256 `0e3af667675b3b48617a0a7115667ec682b0a22d4f5a93475751995594ad70ad`. Återbygge via tools/build-song.ps1 av den bästa spelarens ASM gav en byteidentisk EXE. Övriga rader är enbart storleksprov. Ingen manuell WinMM-uppspelning gjordes.

Den bästa mätkopian är 445 byte mindre än §49 och ligger 1 046 byte över 4 KiB. Den kräver att ovanstående villkor är uppfyllda. Normal export från JSON använder fortfarande §49.

## Vad som kan användas generellt

Prioritera en separat kandidat som känner igen likadana arraygrupper oberoende av nodnamn. Kontrollera samtliga patchar, delade layouter, typ, ordning, längd och förskjutning. Kräv att varje anrop flyttar basen rätt även vid grenar och att varje startposition ryms i vald bredd. Nästa kandidat kan förena likvärdiga loopar efter att överskrivna privata tilldelningar tagits bort. Kontrollera hoppmål, återkoppling, tillstånd över samplegränser och sidoeffekter före omskrivning.

För kortare konstantkolumner bör kompilatorn behålla uttryckens ursprung fram till valet mellan lagring och beräkning. Tillåt bara återbildning som bevarar varje Float32-bit inklusive tecknet på noll. I mätkopian är alla tabellindex högst 30 och kan läsas med teckenutökning. För större index krävs korrekt osignerad läsning eller bredare lagring. Alla storleksval behöver jämföras mot oförändrad kandidat efter packning och ljudkontroll. Fler operationer i sampleloopen kan påverka renderingstiden, som inte har jämförts här.
