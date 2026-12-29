# COFF-sektioner i Fluxerator och 4klang

Förstudie på master 8183e93. Frågan är hur mycket uppdelning av samma spelare i flyttbara COFF-sektioner påverkar hela den packade EXE-filen. Alla byggen använder en enda OBJ. Antalet OBJ-filer varierades alltså inte.

## Kontrollerad jämförelse

Använd samma tools/play.asm, NASM 3.02, Crinkler 3.0b och Windows SDK 10.0.26100.0 um/x86 för båda spelarna. Inga ändringar av installationen, produktkoden eller originalfilerna behövs. Referenserna är lokala Fluxerator/Fluxerator-44.asm och 4klang.asm med 4klang.inc från originalets src. Den tidigare uppgiften 2 603 byte gäller en historisk värd. Med dagens gemensamma värd och INSTANT vid 4 MB blir originalet 2 620 byte och Synthen 6 432 byte. Synthens EXE är byteidentisk med [fas 44](dsp-44.md).

**4klang.** Kopiera båda originalfilerna till vardera av två arbetskataloger. Behåll %define USE_SECTIONS i den ena och kommentera bort bara denna definition i den andra. 4klang använder en callee-cleanup-retur (ret 4) i båda lägena och har olika symbolnamn. Lägg följande i song.asm och utelämna suffixet @4 i anropet när USE_SECTIONS är avstängt. Den femte raden lägger en separat kopia av argumentet på stacken så att play.asm kan använda cdecl som vanligt.

~~~nasm
%include "4klang.asm"
%define SONG_SAMPLES MAX_SAMPLES
section .text
_synthen_render:
    push dword [esp+4]
    call __4klang_render@4
    ret
~~~

**Synthen.** Skapa fyra kopior av samma exporterade ASM som song.asm. Basen förblir oförändrad. I dataprovet infogas sex direktiv före var sin etikett enligt nedan. Behåll hela patchströmmen sammanhängande och ändra inga relativa offsetuttryck. I kodprovet börjar en ny kodsektion vid varje node_N och kernel_N där N är ett decimalt heltal. Behåll svansar, lokala hopp och fortsättningar i samma sektion som respektive rutin. Kontrollera att föregående rutin har en ovillkorlig överföring av kontrollen. Denna uppdelning är kontrollerad för den angivna exporten. Kombinationsprovet gör båda ändringarna.

~~~python
# s är innehållet i Fluxerator-44.asm med LF. Använd import re.
if data:
    for i, label in enumerate(["sequences", "note_pattern_pool", "voice_bases",
                               "array_bases", "array_sizes", "patches_data"]):
        s = s.replace("\n" + label + ":", f"\nsection .sd{i} data align=1\n" + label + ":")
if code:
    s = re.sub(r"^(node|kernel)_(\d+):",
               lambda m: f"section .{m[1][0]}{m[2]} code align=1\n" + m[0], s, flags=re.M)
~~~

Antalet sektioner läses ur COFF-huvudet vid byte 2 som little-endian u16. Originalet ensamt har 32 med USE_SECTIONS. I denna jämförelse inkluderar objektet också värden. Då är antalen 3 och 34 för 4klang samt 3, 9, 46 och 52 för Synthen. Antalet omfattar även tomma och oinitierade sektioner. Det anger inte hur många block Crinkler kan ordna fritt.

## Byggkommandon

Kör i respektive arbetskatalog. Sätt $hostAsm till den absoluta sökvägen för tools/play.asm, $crinkler till Win64/Crinkler.exe och $lib till SDK-katalogen um/x86. Variera $mode, $mb och $tries enligt tabellen. Använd eget filnamn per mätpunkt. Båda använder samma NASM-flaggor utan -Werror eftersom 4klang ger 38 label-orphan-varningar för etiketter utan kolon. Crinkler varnar om hopp till startpunkten när den ligger efter annan kod.

~~~powershell
nasm -f win32 -p song.asm $hostAsm -o player.obj
$key = "$mode$tries-$mb"
& $crinkler /SUBSYSTEM:WINDOWS /ENTRY:play_start "/COMPMODE:$mode" /HASHTRIES:1 "/HASHSIZE:$mb" "/ORDERTRIES:$tries" "/OUT:$key.exe" "/REPORT:$key.html" player.obj "$lib/kernel32.lib" "$lib/winmm.lib" "$lib/user32.lib"
~~~

## Resultat i byte

Varje rad håller alla Crinkler-flaggor konstanta mellan kolumnerna. Jämför inom samma motor för att isolera sektionsvalet. Order anger ORDERTRIES. Noll innebär heuristisk placering utan extra sökning. INSTANT hoppar över den sökningen. Se [Crinklers manual](https://github.com/runestubbe/Crinkler/blob/f74d964b28635c4f0e7d72a08be71b1bed978371/doc/manual.txt) och [algoritmstudien](crinkler-43.md).

| Läge | MB | Order | 4klang av | 4klang på | Synthen bas | Data | Kod | Båda |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| INSTANT | 4 | 0 | 2631 | 2620 | 6432 | 6417 | 6429 | 6417 |
| FAST | 4 | 0 | 2561 | 2557 | 6397 | 6355 | 6443 | 6443 |
| FAST | 4 | 100 | 2568 | 2543 | 6413 | 6456 | 6400 | 6381 |
| FAST | 4 | 1000 | 2560 | 2549 | 6368 | 6354 | 6382 | 6420 |
| SLOW | 4 | 0 | 2559 | 2560 | 6726 | 6475 | 6550 | 6548 |
| SLOW | 4 | 100 | 2548 | 2549 | 6728 | 6550 | 6577 | 6526 |
| FAST | 48 | 100 | 2497 | 2479 | 5922 | 5846 | 5860 | 5803 |
| INSTANT | 64 | 0 | 2552 | 2539 | 5971 | 5962 | 5954 | 5943 |
| FAST | 64 | 0 | 2496 | 2496 | 5915 | 5906 | 5857 | 5849 |
| FAST | 64 | 100 | 2495 | 2479 | 5909 | 5836 | 5845 | 5793 |
| FAST | 64 | 1000 | 2493 | 2463 | 5891 | 5863 | 5826 | 5788 |
| SLOW | 64 | 0 | 2489 | 2494 | 5871 | 5883 | 5851 | 5838 |
| SLOW | 64 | 100 | 2487 | 2474 | 5870 | 5819 | 5851 | 5799 |

Alla 78 filstorlekar är kontrollerade mot både PE-filen och länkarens logg. En länkning per kombination. Resultaten gäller denna låt och dessa verktygsversioner.

## Vad ger besparingen?

Med en ändring i taget går det att förklara hela skillnaden på 644 byte för Synthen. Fördelningen mellan stegen beror på i vilken ordning man gör dem.

| Ändring sedan föregående rad | EXE, byte | Sparat i steget |
|---|---:|---:|
| Bas med INSTANT, 4 MB, ingen sökning | 6 432 | – |
| Byt till FAST | 6 397 | 35 |
| Höj HASHSIZE till 64 MB | 5 915 | 482 |
| Sätt ORDERTRIES till 1 000 | 5 891 | 24 |
| Dela både kod och data | 5 788 | 103 |

* **Sektioner.** Med INSTANT och 4 MB sparade uppdelningen 15 byte i Synthen och 11 i 4klang. Med FAST, 64 MB och 1 000 försök sparade den 103 respektive 30 byte. Effekten kan byta tecken. Med FAST, 4 MB och ingen sökning blev både kod- och dataindelning tillsammans 46 byte större än basen. Delade sektioner kan även ändra hoppavstånd, relokeringar och utfyllnad. Det är alltså effekten av att byta layout, inklusive dessa ändringar, som mäts.
* **Hashtabell.** För Synthen utan sektionsdelning med FAST och noll ordningsförsök rapporterade Crinkler samma idealkostnad 5 553,02 byte i båda fallen. Vid 4 MB gick 531,98 byte förlorade på hashning och vid 64 MB 48,98 byte. Skillnaden i hela EXE-filen blev 482 byte. Mer omfattande modellval kan ge fler kollisioner. SLOW med 4 MB gav i samma jämförelse 952,17 byte i rapporterad hashförlust.
* **Minneskostnad.** HASHSIZE anger utrymme för uppackarens räknare. Läs PE-fältet SizeOfImage vid PE-signaturen + 80. Med FAST, 100 ordningsförsök och båda uppdelningarna var fältet 53 524 203 byte vid 4 och 48 MB, respektive 67 352 299 byte vid 64 MB. Det är en virtuell bildstorlek, inte uppmätt fysiskt arbetsminne. 48 MB gav 5 803 byte på disk och 64 MB gav 5 793 vid samma antal försök. Det är värt att pröva storlekar som ryms i den redan stora renderingsbuffertens minnesbudget. Jämför alltid minne och packad storlek för aktuell låt.
* **Ordning.** Fler försök garanterar inte en mindre slutfil. Med FAST och 4 MB ökade båda uppdelningarna från 6 381 till 6 420 byte mellan 100 och 1 000 försök. Behåll därför föregående vinnare när nya alternativ provas.

Med samma bästa uppmätta inställningar för båda spelarna är avståndet 5 788 − 2 463 = 3 325 byte. Till 4 096 återstår 1 692 byte. Sektionerna förklarar bara en liten del av skillnaden mellan spelarna. Prova framöver hashtabellens storlek som en egen parameter innan DSP-kod väljs bort på grund av en svag mätning med 4 MB. Ordinarie exportinställningar är oförändrade.

## Ljudkontroll och begränsningar

Storlekarna gäller WinMM-värden. Ljudet kontrolleras genom att byta ut den mot tests/support/render.asm med -DSINGLE_RENDER, /SUBSYSTEM:CONSOLE och /ENTRY:test_start. Den värden skriver rå stereo-PCM till standardutmatningen. För 4klang sparar och återställer testadaptern dessutom x87-tillståndet med FNSAVE och FRSTOR. Inom varje motor jämförs hela bufferten mot dess egen referens. Inga slutsatser dras om ljudlikhet mellan motorerna. 4klang har 5 967 600 stereosamples och Synthen 5 968 421.

4klang utan sektioner kunde provrenderas med rust-lld. Varianten med sektioner nekades av rust-lld på grund av en referens till den borttagna sektionen .g4kcodd. Båda kunde i stället provrenderas med Crinkler INSTANT, 4 MB. Alla tre PCM-filerna var byteidentiska över 47 740 800 byte.

För Synthen gav data, kod och båda tillsammans samma 47 747 368 PCM-byte som den verifierade referensen från fas 44 vid länkning med rust-lld. Dessutom verifierades båda motorerna med uppdelade sektioner i Crinkler-packad testvärd med FAST, 64 MB och både 100 och 1 000 ordningsförsök. Varje PCM var identisk med respektive referens. Testvärden har annan startkod än WinMM-filerna och kan ge en annan sektionsordning. De 78 WinMM-filerna storleksmättes utan manuell uppspelning. Varje enskild länkning har inte ljudtestats.

SHA256 för WinMM-filer med FAST, 64 MB och 1 000 ordningsförsök, med sektioner aktiva i båda spelarna.

| Fil | SHA256 |
|---|---|
| Synthen | BCFAA80D2A12DF071B1A8E5276B3AF7BAB2393DF3A7365C7BB52879969796A96 |
| 4klang | A6B22764775A2130B6E52375C9ED7B4DCFC9D5D64C891C3D9C147313A14BC066 |
