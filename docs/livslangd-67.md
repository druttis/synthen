# Livslängd för DSP-värden

**Det lokala provet minskar Fluxerator med 198 byte till 6 497 byte.** Av vinsten kommer 190 byte från instruktioner och 8 från oanvända konstanter. Två viktiga resultat är att DLL tjänar mest på bevis om heltalsindex och att en godkänd ljudjämförelse ensam kan missa avrundningsfel. Ordinarie export är kvar på [§66](patchoperander-66.md).

## Tre rutiner före länkning

Varje cell visar antal instruktioner och deras sammanlagda storlek i byte. Originalets VCO inkluderar de tre separata vågformernas kod enligt [§60](instruktioner-60.md). Anrop räknas vid anropsstället och delade hjälpare ligger utanför rutinerna.

| Rutin | Original 4klang | Synthen §66 | Lokalt prov | Sparade kodbyte |
|---|---:|---:|---:|---:|
| ENV | 46 / 116 | 130 / 352 | 113 / 313 | 39 |
| VCO | 90 / 234 | 198 / 507 | 179 / 454 | 53 |
| DLL | 72 / 199 | 164 / 467 | 126 / 369 | 98 |
| Tre rutiner | 208 / 549 | 492 / 1 326 | 418 / 1 136 | 190 |
| Hela spelaren | 548 / 1 434 | 976 / 2 897 | 902 / 2 707 | 190 |
| Initierade data | 3 097 | 3 798 | 3 790 | |
| **Totalt** | **4 531** | **6 695** | **6 497** | |

### Var instruktionerna skiljer sig

Tabellen delar upp alla instruktionsbyte i de tre rutinerna. Kolumnerna följer mnemonik. FLD/FILD och lagring omfattar även stackoperationer mellan register. Övrig x87 inkluderar FLD1, FLDZ, jämförelser och aritmetik. Styrning omfattar hopp, LOOP-varianter, CALL och RET. Resterande instruktioner omfattar heltal, adressberäkning och registerhantering.

| Rutin | FLD/FILD | FST(P)/FIST(P) | Övrig x87 | Styrning | Resterande |
|---|---:|---:|---:|---:|---:|
| ENV 4klang | 9 | 5 | 29 | 40 | 33 |
| ENV §66 | 63 | 84 | 78 | 50 | 77 |
| VCO 4klang | 14 | 17 | 117 | 63 | 23 |
| VCO §66 | 121 | 102 | 132 | 59 | 93 |
| DLL 4klang | 18 | 24 | 86 | 12 | 59 |
| DLL §66 | 94 | 77 | 73 | 55 | 168 |

I VCO står de två första kolumnerna för 192 av 273 extra byte. I DLL är den största enskilda skillnaden i stället de 109 extra bytena i sista kolumnen. Originalet använder en räknad loop och låter fler värden leva i register. Synthen kontrollerar även redigerbara index och konverterar vissa heltal via x87.

## Isolerade ingrepp

Varje rad utgår från samma §66-export med 3 798 databyte. Avkoda om hela spelaren efter varje ändring eftersom även andra hopp kan byta längd.

| Ingrepp | Instruktioner | Kodbyte | Sparat |
|---|---:|---:|---:|
| ENV, behåll jämförelseflaggor och förenkla tillstånd | 962 | 2 870 | 27 |
| VCO, återanvänd två logiska uttryck | 970 | 2 870 | 27 |
| Kortare livslängd för lokala flyttal i alla tre | 963 | 2 864 | 33 |
| DLL, håll positioner i EAX | 961 | 2 866 | 31 |
| VCO, tre tvåpotensskalningar | 970 | 2 885 | 12 |
| DLL, bevisa gränserna med tabell och instansvärden | 956 | 2 840 | 57 |
| **Kombination före rensning av konstanter** | **902** | **2 707** | **190** |

De isolerade vinsterna summerar till 187 byte. Kombinationen sparar ytterligare tre i ENV. När sista referensen till heltalen 2 och 59 684 i literalpoolen försvinner kan även två fyrabytesposter tas bort. Jämförelsen mot 59 684 för läsning ligger kvar som en omedelbar operand.

### ENV

- Behåll `running`, `e` och `stage` mellan sample. Behåll utgångarna som senare noder eller ACTIVE läser. Den första nollningen av `live` skrivs över på alla vägar. Ingen läsning via ett indirekt ingångsindex träffar den platsen i de 20 anropen.
- 4klang använder resultatet av FUCOMI både för FCMOV och efterföljande hopp. I provet återanvänds också flaggorna över FCMOV och FSTP. Efter max med noll eller sustain hoppar JA förbi uppdateringen. Efter min med ett går oordnad jämförelse till uppdatering och JB förbi den. Detta bevarar valet vid NaN och likhet. Höj `stage` med INC där ingångsvärdet redan är bevisat 0 respektive 1.
- `modDecay` används en gång. Lägg upp operanderna inför additionen och välj FADD mot projektminne eller lokal ingång i respektive gren. Det undviker både temporärplats och återläsning. Vinsten är 9 byte i det separata flyttalsprovet.

### VCO

- `ph` och `step` måste överleva mellan sample. Behåll resultatet av gate AND trigger i AL över den villkorliga fasnollningen. Beräkna också jämförelsen av `pos` och `color` en gång före vågformsvalet. Spara flaggorna i AH med LAHF och återställ med SAHF vid de tre grenarna. AH måste vara ledigt och inget anrop får skriva över det före sista användningen.
- Åtta vägar lämnar ett värde för `wave`. Låt alla vägar nå samma Float32-lagring med ett värde på x87-stacken. Samma avrundning sker före klippningen. Det sparar 14 byte. Kontrollera stackdjup och att ingen läser destinationen före sammanflödet.
- Brusets signerade heltal kan skalas med −2⁻³¹ före Float32-lagring eftersom skalningen är exakt och alla icke-nollresultat ryms i normalområdet. Dubbleringen av redan begränsad `shape` är också exakt. Vid multiplikation av ett avrundat tonhöjdsvärde med 128 behövs separat kontroll av exponentområdet eller bevis att efterföljande addition inte kan ändra utfallet vid overflow. Använd aldrig en generell regel att ta bort avrundning vid valfri tvåpotens.

### DLL

- Behåll LFO-fas, tidigare insignal till DC-filtret, DC-tillstånd, index, dämpningsminne och buffert mellan sample. Både nollvägen och en lyckad läsning lämnar ett Float32-värde för `tap`. Håll detta i ST0. Ladda summan, addera med ST1, lagra summan avrundad och använd kvarvarande tappvärde för dämpningen. Det sparar 10 byte.
- Läs positionen i EAX, nollställ vid behov och spara den korrigerade positionen en gång för skrivningen. Låt EAX behålla läspositionen över addition, villkorlig subtraktion och sista jämförelse. Beräkna skrivadressen med 32-bitars addition när återkopplingsvärdet är färdigt. Detta ersätter heltalsvägen via FILD, FISTP och arbetsminne. EAX måste vara ledigt och ECX fortsätter att adressera den aktuella tappen.
- De 20 enkelanropen använder tabellindex 17–30 och längder 208–59 684. Fem åttatappsanrop ger 40 aktiva läsningar med index 1–16 och längder 1 116–1 642, under gränsen 7 460 per tapp. Det tillåter borttagning av tabellvakten och kontrollerna av positiv längd och övre gräns. Beviset kräver oföränderlig tabell och samtliga instansvärden.
- Varje separat index startar på noll. Efter återställning gäller 0 ≤ pos < length. Nästa sparade index är pos + 1. Största möjliga skrivindex är 59 683 för enkelanrop och 53 861 för övriga, inom bufferten på 59 684 element. Ta bara bort skrivvakten om induktionen gäller och ingen annan skrivare kan ändra index. Behåll både läskontrollen efter wrap och buffertens läsvakt. Modulerad läsposition har andra gränser.

## Två motprov för precision

I §66 finns 5, 20 respektive 6 intilliggande par av FSTP och FLD mot samma Float32-plats vid EBX i ENV, VCO och DLL. Alla 31 par kostar tillsammans 124 byte. Utan dem blev spelaren 6 571 byte och stereoströmmen ändrades.

Att enbart utelämna paret före första `vm_fract` i VCO sparade 4 byte och gav samma ljud för hela låten. Ett separat Win32-prov med spelarens egna hjälprutiner visar ändå felet. Värdet 1 − 2⁻²⁵ avrundas till 1 i Float32 med närmaste jämna. Med avrundningen ger fract då 0. Utan den använder hjälparen det bredare värdet för FRNDINT nedåt och den avrundade kopian för subtraktionen. Resultatet blir 1. Båda motproven är uteslutna från kombinationen.

## Verifiering och prioritering

Använd [§66:s relativa frekvensordnade export](patchoperander-66.md) och originalets 4klang med USE_SECTIONS. Följ aktiva instruktionsintervall enligt §60 med NASM Win32, COFF-symboler och NDISASM. Kontrollera de tre rutinerna mot ENV, OSCILLATOR och delay i `tools/import_4klang.py`. För varje prov, ändra enbart angivna instruktioner i en lokal kopia. Ta bort oanvända literaler först efter kombinationen. Samtliga sex isolerade prov och kombinationen både före och efter rensning gav samma SHA-256 över samtliga 47 747 368 PCM-byte som §66 via `tests/support/render.asm` med TIME_RENDER och SINGLE_RENDER efter de 24 tidtagningsbytena. Ingen manuell lyssning eller tidsjämförelse. Ingen LZ eller Crinkler.

Börja med lokala register- och flaggbeslut och gemensam lagring vid sammanflöden. De kan analyseras utan att tolka en hel låts tabeller. Den största enskilda besparingen kräver därefter intervallanalys över alla instanser. Behåll osäkra avrundningar och kontrollera alltid alternativa grenar, registerlivslängd, stackdjup och alias med egna noder. Mätningarna avser en låt och ger inga garantier om packad storlek.
