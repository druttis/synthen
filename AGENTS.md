# Synthen

Läs [SPEC.md](./SPEC.md) före arbetet. Där finns projektets krav, beteenden och verifieringsfall. Den här filen håller utvecklingsplanen och fasernas status.

## Exportprioritering

Följ SPEC.md §94. Prioritera minsta fungerande packade fil för användarens egna skriptnoder. Bitidentiskt ljud är en bonus. Utred hörbara avvikelser separat och undvik att återinföra precisionskrav i urvalet.

## Tillfälliga fasfiler

Behandla `target/` som tillfälligt arbetsutrymme för den aktuella fasen. Utgå från att hela katalogen kan vara borttagen när nästa fas börjar. Byggfiler, mätningar och provexporter får ligga där. Lägg aldrig Git-arbetskopior, enda exemplar av original eller något som krävs för fortsatt utveckling där. Checka in nödvändig källkod, testdata och dokumentation i projektet. En ny klon ska kunna byggas och köra ordinarie tester utan tidigare fasers filer.

## Sessionsstart

1. Läs [SPEC.md](./SPEC.md), den här filen och [SESSION.md](./SESSION.md). Om användaren skriver ”fortsätt”, återuppta nästa verifierade steg i överlämningen. Nyare instruktioner från användaren har företräde.
2. Kontrollera `git status -sb`, `git log -3 --oneline` och lokala ändringar. Bevara användarens arbete. Kontrollera senaste `origin/master` och öppna PR:er när GitHub är tillgängligt. Verifiera målgren och vilka commits som faktiskt nått master innan du väljer arbetsgren. Redovisa om fjärrstatus inte gick att kontrollera.
3. Jämför faslistan och överlämningen med aktuell kod. Utgå från det faktiska läget om anteckningarna är inaktuella.
4. Återskapa de roller som uppdraget behöver enligt arbetsflödet nedan. I en ny session startar Architect nya subagenter med egna uppdrag. Förutsätt aldrig att gamla agent-ID:n, pågående uppdrag eller minnen finns kvar. Användaren behöver bara tala med Architect.

## Överlämning

Architect underhåller [SESSION.md](./SESSION.md). Uppdatera före avslut när status ändrats och vid byte av fas eller gren. Ersätt inaktuella uppgifter med aktuell gren och bas, PR-status, verifierat arbete, lokala ändringar, kvarstående risker och nästa konkreta steg. Ange vilka kontroller som faktiskt kördes och på vilken kod. Spara inga hemligheter eller tillfälliga agent-ID:n. SESSION.md är en lägesbild. Krav och testreferenser hör enbart hemma i SPEC.md.

## Roller och delegering

Huvudagenten sköter all dialog med användaren och samordnar subagenterna. Starta eller återanvänd separata subagenter vid behov enligt rollerna nedan. Ange roll, uppdrag, relevanta avsnitt i `SPEC.md` och tillåtna ändringar i varje uppdrag. Subagenter rapporterar till huvudagenten och delegerar inte vidare.

| Roll | Ansvar | Skrivansvar |
|---|---|---|
| Architect (huvudagent) | Designbeslut, planering, samordning, integration och slutverifiering | Ensam ansvarig för ändringar i `SPEC.md` och `AGENTS.md`. Kan även integrera kod och tester. |
| Advisor | Ifrågasätt förslag och jämför alternativ med fokus på DSP, kompilator och 4K-budget | Endast läsning |
| Developer | Implementera avgränsade ändringar, skriv och kör tester, rapportera resultat och oklarheter | Kod och tester inom uppdraget |
| Reviewer | Granska självständigt mot specifikationen och hitta regressioner, saknade testfall och risker för realtidsaudio | Endast läsning |

### Pull requests

Architect är PR-ansvarig och sammanställer ändringar, testresultat och kvarstående risker. Developer skriver och kör testerna. Reviewer är oberoende PR-granskare och kontrollerar även att testerna täcker kraven i `SPEC.md`.

Användaren har gett Architect stående uppdrag att avsluta varje färdig och verifierad fas eller delfas med commit på egen gren, push, PR mot `master` och merge. Verifiera att rätt commit nått `origin/master` och uppdatera lokal `master` innan nästa fas påbörjas. Ta bara med ändringar som hör till fasen.

### Arbetsflöde

1. Architect avgränsar uppgiften. Använd Advisor för vägval med tekniska konsekvenser. Architect avgör rutinfrågor och tar upp öppna produktbeslut med användaren.
2. Architect dokumenterar beslutade krav innan de implementeras. Ändra aldrig specifikationen enbart för att få befintlig kod eller tester att stämma.
3. Ge Developer ett tydligt avgränsat uppdrag. Undvik samtidiga ändringar i samma filer. Vid oklara krav rapporterar Developer frågan till Architect och fortsätter med oberoende delar.
4. Låt en separat Reviewer granska större ändringar innan de godkänns. Utgå från `SPEC.md`, den faktiska ändringen och testresultaten. Ange berörd fil, krav, konsekvens och hur varje avvikelse kan verifieras. Skilj kravavvikelser från förbättringsförslag.
5. Architect bedömer fynden, skickar tillbaka fel till Developer och låter Reviewer kontrollera rättningarna. Architect verifierar helheten, uppdaterar fasstatus och sammanfattar utfallet för användaren.

Små ändringar kan hanteras direkt av Architect. Om delegering saknas genomför huvudagenten arbetet själv och redovisar när oberoende granskning uteblivit.

## Tester

- Använd enbart `SPEC.md` som kravkälla för tester. Hänvisa till relevant avsnitt med nummer och rubrik, exempelvis `// SPEC.md §2 – Velocity i patterneditorn`.
- Härled förväntat resultat från specifikationen. Hänvisa inte till fasnummer, `AGENTS.md`, chattbeslut eller nuvarande implementation i testerna.
- Om ett beteende saknas eller är oklart ska Architect förtydliga det i `SPEC.md` innan det låses i ett test. Behandla förslag och öppna frågor som obestämda tills ett beslut dokumenterats.

## Utvecklingsfaser

Håll listan aktuell här. Markera en fas som klar när funktionaliteten är implementerad och verifierad mot `SPEC.md`. Arbeta gärna över fasgränser för att tidigt få en enkel oscillator spelbar från tangentbordet.

- [x] 1. Projektstruktur och datamodell (grundmodell och projektfiler v1)
- [x] 2. DSP-språk, parser och mellanrepresentation (IR)
  - [x] Heltalsfas, vågfunktioner och direkt fasaddition i fabriks-Osc och x87 (§5–7)
  - [x] Valbar afract med 32.32-fas i VM och x87-export (§6–7)
  - [x] Skalära kodnoder, villkor, lokalt minne och översättning till IR
  - [x] Heltal, arrayer, loopar och egna funktioner
  - [x] Beständiga variabler och synliga utgångar per voice samt temporärlagring för ovillkorliga första skrivningar
- [x] 3. Grafkompilator och referens-VM för kodnoder
- [x] 4. Realtidsaudio, voices och MIDI (fristående instrumentförhandslyssning)
- [x] 5. Grafisk patchdesigner och nodbibliotek
  - [x] Projektgemensamma nodtyper, namngivna varianter och Edit All Instances
  - [x] Platt nodgraf med livekopplingar och reglage direkt på noderna. Äldre patchar öppnas utan grupp- och panellayout (§5)
  - [x] Redigerbara fabriksnoder, egna kodnoder och svensk DSP-hjälp med testade exempel
  - [x] Nodfiler, sökning, favoriter, miniatyrer, egna bilder och taggar
  - [x] Storleksändring av fönster och visningslägena Expanded, Compact och Minimal
  - [x] Redigerbar Delay / Reverb med delad stereobuffert och verifierade impulssvar (§5)
  - [x] Oscillator med vågformsval, ratio och fasmodulation, kompakt ADSR och SVF
  - [x] Flera namngivna utgångar, Audio Input, Audio Output och Mono Output samt färdigkopplad stereokedja i Ny FX (§4, §5, §8)
- [ ] 6. Tracker och sequencer
  - [x] Spelbar trackervy med fyra spår, ett loopande pattern, velocity och låtfil
  - [x] Flera patterns och redigerbar låtsekvens
  - [x] Patchpool med sökning, namn, kopior, individuellt patchval per spår och låtfiler v2
  - [x] Namn- och färgredigering för spår och patterns
  - [x] Variabelt antal spår, snabbmeny och kortkommandon för att lägga till och ta bort spår samt navigering i patterneditor och routingvy
  - [x] Namngivna, fällbara sektioner samt Page Up/Down utan wrap
  - [x] Valbara rader per slag och patternlängd med bekräftelse före dataförlust
  - [ ] Fällbara spårrubriker och återstående trackerbeslut i §9
  - [x] F5 och liveändringar av delade instrument och FX under uppspelning i patchvyn (§2, §4)
- [x] 7. FX-routing i trackern
  - [x] Track till FX-lane och Master för låt, tangentbord och MIDI, med liveändringar av FX (§4)
  - [x] Ta bort patchar och FX-lanes med uppdaterade referenser (§2, §4)
  - [x] Destination per sektion, tomma stereolanes och återkoppling med ett samples fördröjning (§4)
  - [x] Effektpatchar med audioin, separat lane-minne och stereo via audioout i referensmotorn (§4)
- [ ] 8. Export och packning
  - [x] Första stackspelaren för raka DSP-uttryck och OUT med vänster, höger och båda kanalerna (§4, §7, §8)
  - [x] Villkor, jämförelser och namngivna reglage i stackspelaren med verifierad SVF (§7)
  - [x] Gemensam random() per spelare, verifierad OSC med reproducerbart frö (§7)
  - [x] Grafkopplingar med återkoppling och verifierad OSC → SVF → Output (§7)
  - [x] Skalära heltal, rena funktioner, aout och gemensam röstfördelning för startinstrumentet (§3, §6, §7)
  - [x] Arrayer och loopar i stackspelaren med verifierad stereodelay (§6, §7)
  - [x] Typade param, nparam och samma precision i förhandslyssning och stackspelare (§7)
  - [x] modin med redigerbart bipolärt djup i designern, VM och stackspelaren (§5–8)
  - [x] Konstantvikning och eliminering av död kod för fristående noder med fasta reglage (§7)
  - [x] Rena signalportar med implicit noll och Mul i startpatchen (§5–8)
  - [x] OSC och SVF med separata grundparametrar och modin, verifierade med LFO i båda motorerna (§5–7)
  - [x] Specialisera en fast patchgraf med designerns värden och ta bort döda signalvägar och parametrar (§7)
  - [x] Konstantvikning genom framåtriktade kablar, summor och modin med bevarad återkoppling (§7)
  - [ ] Migrera återstående fabriksreglage och specialisera hela låtens patchar, inklusive borttagning av döda parametrar (§7)
  - [x] 8.1 Låtkompilator med automatiska patternpooler, gemensam röstkapacitet, patchström och sektionsordning (§2–4, §7)
  - [x] 8.2 NASM-data med direkta offsetreferenser, använda opcodes och Win32-verifiering (§7)
  - [x] 8.3 Generera specialiserad x87-interpreter för Win32 (§7)
  - [x] 8.4 Förrendera låten och jämför med Rust-motorn (§7)
  - [x] 8.5 Dela identisk patchkod och stora nodrutiner med egna bindningar per instans (§7)
  - [x] 8.6 Förberäkna minneslayout, typade laddningar, initialvärden och ACTIVE i NASM-exporten (§7)
  - [x] Fristående song.exe med separat WinMM-uppspelning (§7)
  - [x] 8.7 Generera låtspecifika nodopcodes och x87-rutiner med stackkopplingar mellan noder (§7)
  - [x] 8.8 Direktlänkning med Crinkler (§7)
- [ ] 9. Storleksoptimering
  - [x] Signerad 32-bitars slumpgenerator i Rust och x87 med verifierad packad storlek (§6–7)
  - [x] Eliminera neutral aritmetik efter koddelning och normalisera enstaka läsställen direkt (§7)
  - [x] Jämför specialized, shared och hybrid på packad EXE och välj minsta automatiskt (§7)
  - [x] Direkt x87-kod för upprepade operationer, verifierad med Crinkler och bitidentisk rendering (§7)
- [x] 10. Utökat nodbibliotek, ljuddesign och fysisk modellering (§10)
  - [x] 10.1 Gemensam Osc och LFO, sju vågformer, PWM, Note/Hz/Sync, BPM och 16 reglagerader (§5–7)
  - [x] 10.2 Distortion, Bit Reducer, Decimator, Wavefolder, Saturator och DC Blocker
  - [x] 10.3 Verktygsnoder, ljudkällor, envelopes och modulation
  - [x] 10.4 Stereo, filter och dynamik
  - [x] 10.5 Bibliotekskategorier, fabriksinstrument, effektpatchar och demolåtar
  - [x] 10.6 Voice och Global i graf, förhandslyssning och export (§10)
  - [x] 10.7 Föregående utgång från röst, spår och FX-lane samt fysisk modellering
  - [x] 10.8 Verifiera ljud, kompatibilitet och packad storlek
- [x] 11. Global-lanes före spåren och namngivna signaler för instrument och FX (§11)
- [x] 12. Exportoptimering (§12)
  - [x] 12.1 Direktläsning av Global-signaler
  - [x] 12.2 Konstantvikning mellan patchar
  - [x] 12.3 Eliminera onödig temporärlagring i x87
  - [x] 12.4 Specialisera sequencern
  - [x] 12.5 Automatisk jämförelse och verifiering av packade varianter
  - [x] 12.6 Valbar rösthantering per låt
  - [x] 12.7 Separata inliningprov med Crinkler

- [x] 13. Tidig konstantvikning och färre röstplatser (§13)
  - [x] 13.1 Sprid bevisade Global-konstanter genom patchar och modin
  - [x] 13.2 Ta bort döda grenar och oanvänd lagring
  - [x] 13.3 Verifiera ljud, röstminne och packad storlek

- [x] 14. DSP-patternmatchning och automatisk outlining (§14)
  - [x] 14.1 Identifiera återkommande instruktionssekvenser i hela låtens DSP
  - [x] 14.2 Extrahera identiska kodblock till gemensamma delrutiner
  - [x] 14.3 Parametrisera olika konstanter och minnesadresser
  - [x] 14.4 Kombinera outlining och inlining
  - [x] 14.5 Välj minsta packade EXE med Crinkler
  - [x] 14.6 Verifiera bitidentiskt ljud, storlek och renderingstid

- [x] 15. Normaliserade konstanter vid packning (§15)

- [x] 16. Kort random i x87 (§16)

- [x] 17. Projektgemensam DSP-kod och utbytbart standardbibliotek (§17)
  - [x] 17.1 Projektkod
  - [x] 17.2 Projektminne
  - [x] 17.3 Sidoeffekter
  - [x] 17.4 Standard Library
  - [x] 17.5 Ersättning
  - [x] 17.6 Project DSP-editor
  - [x] 17.7 Gemensam optimering
  - [x] 17.8 Anrop vid packning
  - [x] 17.9 Verifiering

- [x] 18. Maskinkod i editorn (§18)
  - [x] 18.1 Mät referens-VM
  - [x] 18.2 JIT för typad DSP-IR på x86-64
  - [x] 18.3 Arrayer, loopar och beständigt tillstånd
  - [x] 18.4 Pre, Voice, Post och projektminne
  - [x] 18.5 Bakgrundskompilering och säkert byte
  - [x] 18.6 Optimering över nodgränser
  - [x] 18.7 Automatisk jämförelse mot VM
  - [x] 18.8 Mätning med komplexa instrument
  - [x] 18.9 Skydd mot subnormala tal i editorn (§18.9)

- [x] 19. Frekvensordnade opcodes i x87-exporten (§19)
  - [x] 19.1 Räkna opcodes i färdigoptimerade patchströmmar
  - [x] 19.2 Generera originalordning, fallande och stigande frekvens
  - [x] 19.3 Verifiera hopptabell, strömgränser och bitidentisk PCM
  - [x] 19.4 Jämför Crinkler-storlek och välj minsta verifierade EXE

- [x] 20. Storleksanalys och vidare optimering av Win32-exporten (§20)
  - [x] 20.1 Kartlägg bytefördelningen i song.asm och den packade spelaren
  - [x] 20.2 Specialisera spelaren efter låtens struktur
  - [x] 20.3 Sök automatiskt efter kod- och datalayout som Crinkler packar bättre
  - [x] 20.4 Pröva alternativa kodningar av pattern- och sekvensdata
  - [x] 20.5 Planera x87-stacken över nodgränser
  - [x] 20.6 Återanvänd register mellan DSP-noder
  - [x] 20.7 Förkorta Win32-startkoden
  - [x] 20.8 Pröva matematiskt ekvivalenta DSP-uttryck
  - [x] 20.9 Dela konstantpool med befintliga datasekvenser
  - [x] 20.10 Jämför direktkompilerade patchar med opcode-dispatch
  - [x] 20.11 Verifiera ljud och uppspelning samt välj minsta packade EXE

- [x] 21. Inbyggd storleksoptimering och packning i Synthen (§21)
  - [x] 21.1 Exportdialog med F6, format, optimeringsval och verktygskontroll
  - [x] 21.2 Gemensam packning i Rust för editor och CLI
  - [x] 21.3 Kandidatgenerering före och efter inlining
  - [x] 21.4 Direktbygge med NASM och Crinkler
  - [x] 21.5 Packa först och ljudverifiera i stigande storleksordning
  - [x] 21.6 Förloppsindikator, minsta verifierade storlek, avbrott och säker publicering
  - [x] 21.7 Verifiering mot befintlig packning

- [x] 22. Kortare genereringstid i Win32-spelaren (prioritet 1, §22)
  - [x] 22.1 Reproducerbar tidmätning och profilering av x87-renderingen
  - [x] 22.2 Lokalisera subnormaler och jämför fullt och selektivt skydd
  - [x] 22.3 Hoppa över säkert inaktiv DSP med bevarade effektsvansar
  - [x] 22.4 Minska minnestrafik, avrundningar och heltalskonverteringar
  - [x] 22.5 Flytta stabila beräkningar ut ur sampleloopen
  - [x] 22.6 Verifiera kombinationer, ljud och packad storlek per låt

- [x] 23. Återanvändning av DSP-operationer (§23)
  - [x] 23.1 Import som nodgraf
  - [x] 23.2 Parametriserad DSP-ström

- [x] 24. Kompakt DSP-interpreter (§24)
  - [x] 24.1 Gemensam bytekodstolk för återkommande DSP-operationer
  - [x] 24.2 Kompakt parameterström med 8-bitars operander
  - [x] 24.3 Implicit adressering av nodminne
  - [x] 24.4 Delade delay- och filterrutiner
  - [x] 24.5 Färre x87-avrundningar
  - [x] 24.6 Stackbaserad signalrouting
  - [x] 24.7 Automatiskt urval mellan Native, Shared och Bytecode samt verifiering

- [x] 25. Gemensam verktygsrad och sidflikar för Tracker, Instrument, Global och FX (§25)

- [x] 26. Nodbibliotek i instrumentpanelen, fast spårbredd och visning av velocity (§2, §26)

- [x] 27. Kompakta noder och noddialog för parametrar och DSP (§27)

- [x] 28. Nodfärg efter signalportar och diamantformad modulationsingång (§28)

- [x] 29. Delade noddefinitioner, Make Unique och redigerbar nodrubrik (§29)

- [x] 30. Explicit typ för lokala DSP-variabler (§30)
- [x] 31. Tillfälligt borttaget demomaterial (§31)
- [x] 32. Visningsnamn för DSP-portar (§32)
- [x] 33. Flikverktyg, DSP-flik, ett startspår och kolumnhjälp (§33)

- [x] 34. Projektgemensamma ackumulatorer och noderna READ och ACCUMULATE (§34)
  - [x] 34.1 Projektminne per sample i VM, JIT och export
  - [x] 34.2 READ och ACCUMULATE i nodbiblioteket
  - [x] 34.3 Eliminera oanvända ackumulatorer vid export
  - [x] 34.4 Verifiera ljud, minne, genererad kod och packad storlek

- [x] 35. Gemensam signalstack och standardoperatorer (§35)
  - [x] 35.1 Kartlägg befintliga stacklänkar och dispatch
  - [x] 35.2 Stackkontrakt för nodrutiner
  - [x] 35.3 Standardoperatorer för stack och minne
  - [x] 35.4 Livslängd och flera läsare över nodgränser
  - [x] 35.5 Stackbudget och säker minnesväg
  - [x] 35.6 Kanalhantering och summering
  - [x] 35.7 Exportlokala opkoder, frekvensordning och packning
  - [x] 35.8 Verifiera ljud, precision, renderingstid och packad storlek

- [x] 36. Avveckling av Global-fliken och förstudie av gemensam FX-patch (§36)
  - [x] 36.1 Ta bort Global-fliken och låtens Global-patchar med bevarad spårlokal Global
  - [x] 36.2 Avvisa äldre låtar som kräver låtens Global-routing utan migrering
  - [x] 36.3 Utred gemensam FX-graf med namngivna ingångar ([mätning](docs/shared-fx.md))
  - [x] 36.4 Kör projektets pre_sample efter nollställning av accum och före spåren

- [x] 37. Signalingångar, konstantoperatorer och temporär lagring (§37)
  - [x] 37.1 OP_0, OP_1, OP_NCONST och OP_CONST
  - [x] 37.2 Jämför direktomvandling, befintlig spegel och fast normaliseringstabell
  - [x] 37.3 Verifiera opkodordning, ljud och packad storlek
  - [x] 37.4 Ersätt modin med in
    - [x] Tillåt konstanta standardvärden
  - [x] 37.5 Migrera fabriksnoder och äldre patchar, ta bort diamantportar och djupreglage
  - [x] 37.6 Inför livslängdsbaserad temporär lagring i JIT och export
  - [x] 37.7 Verifiera ingångar, migrering, stackdjup, precision och minnesåtgång
  - [x] 37.8 Automatisk exportprecision med bitidentisk Float32-referens

- [x] 38. Gemensam FX-patch med namngivna ingångar (§38)
  - [x] 38.1 Direkt FX-flik och stereokedja
  - [x] 38.2 Namngivna ingångar och destinationsval i spårrubrikens meny
  - [x] 38.3 Färdig spårmix till FX i förhandslyssning, JIT och export
  - [x] 38.4 Gemensam Last FX och återkoppling
  - [x] 38.5 Låtfiler och verifiering av äldre Master

- [x] 39. SETTINGS och låtens samplingsfrekvens (§39)
  - [x] 39.1 Inställningar per låt
  - [x] 39.2 En gemensam DSP-frekvens
  - [x] 39.3 Matchande ljudström utan omsampling

- [x] 40. NEW i patchredigeraren (§40)

- [x] 41. Implicit minnesadressering och kompaktare patchströmmar (§41)
  - [x] 41.1 Implicita arrayadresser
  - [x] 41.2 Kompaktare patchströmmar
  - [x] 41.3 Kombination och verifiering

- [x] 42. Kompakt x87-kod för återkommande DSP-operationer (§42)
  - [x] 42.1 Gemensamma DSP-rutiner
  - [x] 42.2 Enhetlig minneslayout och implicit adressering
  - [x] 42.3 Signalrouting på x87-stacken
  - [x] 42.4 Färre explicita avrundningar
  - [x] 42.5 Specialisering och verifierat storleksval

- [x] 43. Crinkler-medveten export (§43)
  - [x] 43.1 Crinklers algoritm
  - [x] 43.2 Originalets arkitektur
  - [x] 43.3 Kostnadsmodell
  - [x] 43.4 Arkitektur
  - [x] 43.5 Experimentell exportör
  - [x] 43.6 Jämförelse

- [x] 44. Gemensamma parametriserade DSP-rutiner med implicit adressering (§44)
  - [x] 44.1 Implicit arbetsbas
  - [x] 44.2 Stegvisa parametrar
  - [x] 44.3 Storlek och ljud

- [x] 45. Representation av DSP-operationer vid export (§45)
  - [x] 45.1 Kartlägg kostnaden för DSP
  - [x] 45.2 Jämför operationsgränser
  - [x] 45.3 Separat prototyp och korrekthet
  - [x] 45.4 Verifiera och välj representation

- [x] 46. Automatisk optimering av Crinkler och COFF-sektioner (§46)
  - [x] 46.1 Säkra sektionsgränser
  - [x] 46.2 Begränsad länksökning
  - [x] 46.3 Verifiering, publicering och återbygge
  - [x] 46.4 Mätning

- [x] 47. Integrerad DSP-optimering från projektfil (§47)
  - [x] 47.1 Generera alternativ
  - [x] 47.2 Packa och verifiera
  - [x] 47.3 Mätning

- [x] 48. En nodtyp per 4klang-rutin vid import (§48)
  - [x] 48.1 Delade definitioner
  - [x] 48.2 Delay och ljud
  - [x] 48.3 Verifiering

- [x] 49. Delad delaytabell och kontroll mot 4klang (§49)
  - [x] 49.1 Konstantarrayer i Project DSP
  - [x] 49.2 4K DLL
  - [x] 49.3 Kontroll
  - [x] 49.4 Närmare originalets rutiner

- [x] 50. Förstudie av Synthens nodoperander (§50, [mätning](docs/operandanalys-50.md))

- [x] 51. Generell optimering av Synthens nodoperander (§51, [mätning](docs/operander-51.md))
  - [x] 51.1 Kandidater och säkerhet
  - [x] 51.2 Kompakta kolumner
  - [x] 51.3 Delade loopar och heltal
  - [x] 51.4 Stegad arraybas
  - [x] 51.5 Kontroll

- [x] 52. En genererad rutin per DSP-definition (§52, [mätning](docs/definitioner-52.md))
  - [x] 52.1 Definition och räckvidd
  - [x] 52.2 Gemensam specialisering
  - [x] 52.3 Kod och bindningar
  - [x] 52.4 Verifiering

- [x] 53. Fast relativ minneslayout per DSP-definition (§53, [mätning](docs/relativ-layout-53.md))
  - [x] 53.1 Instansens arbetsminne
  - [x] 53.2 Adressering och säkerhet
  - [x] 53.3 Verifiering

- [x] 54. Stackbaserad signaltransport och destinationsstyrd modulation (§54, [mätning](docs/stacktransport-54.md))
  - [x] 54.1 Anrop och retur
  - [x] 54.2 Relativ hopptabell
  - [x] 54.3 Separata strömmar
  - [x] 54.4 Gemensamt stackkontrakt
  - [x] 54.5 Destinationsstyrd modulation
  - [x] 54.6 Verifiering

- [x] 55. Flervalsvillkor och kompakta selektorer (§55, [mätning](docs/selektorer-55.md))
  - [x] 55.1 switch, case och default
  - [x] 55.2 Befintliga villkor
  - [x] 55.3 Gemensam selektor
  - [x] 55.4 Direkt villkorskod
  - [x] 55.5 Bitpackning
  - [x] 55.6 Specialisering
  - [x] 55.7 Verifiering

- [x] 56. Signaltransport genom villkor (§56, [mätning](docs/signalgrenar-56.md))
  - [x] 56.1 Nåbarhet per instans
  - [x] 56.2 Delade adressoperander
  - [x] 56.3 Stack genom statiska grenar
  - [x] 56.4 Verifiering

- [x] 57. Stacklänkar i instrument (§57, [mätning](docs/instrumentlankar-57.md))
  - [x] 57.1 Kartläggning
  - [x] 57.2 Olästa skrivningar
  - [x] 57.3 Samordnade signalvägar
  - [x] 57.4 Verifiering

- [x] 58. Stackbaserad signal-IR för export (§58, [mätning](docs/stack-ir-58.md))
  - [x] 58.1 Anrop och kontrakt
  - [x] 58.2 Stackplanering och routing
  - [x] 58.3 Säker sänkning
  - [x] 58.4 Export och verifiering

- [x] 59. Kostnad för stackrouting (§59, [mätning](docs/routing-59.md))

- [x] 60. Instruktionskostnad per DSP-rutin (§60, [mätning](docs/instruktioner-60.md))

- [x] 61. Kompakt x87-kod för stack-IR (§61, [mätning](docs/kompakt-x87-61.md))
  - [x] 61.1 Parameterbas
  - [x] 61.2 Heltalskod
  - [x] 61.3 Jämförelser och villkor
  - [x] 61.4 Avrundning
  - [x] 61.5 Integration och verifiering

- [x] 62. Avrundning i DSP (§62, [mätning](docs/avrundning-62.md))
  - [x] 62.1 Funktioner
  - [x] 62.2 Motorer och export
  - [x] 62.3 Import och verifiering

- [x] 63. Genomgång av importerad DSP och genererad kod (§63, [mätning](docs/dsp-genomgang-63.md))

- [x] 64. Generella kodval i stack-compact (§64, [mätning](docs/kodval-64.md))
  - [x] 64.1 Flyttal
  - [x] 64.2 Villkor
  - [x] 64.3 Index och register
  - [x] 64.4 Verifiering

- [x] 65. Datakostnad före packning (§65, [mätning](docs/datagranskning-65.md))

- [x] 66. Kortare patchoperander i stack-compact (§66, [mätning](docs/patchoperander-66.md))
  - [x] 66.1 Exakta flyttalsoperander
  - [x] 66.2 Villkorliga adresser
  - [x] 66.3 Flaggor
  - [x] 66.4 Integration och verifiering

- [x] 67. Livslängd för DSP-värden (§67, [mätning](docs/livslangd-67.md))

- [x] 68. Livslängdsoptimering i stack-compact (§68, [mätning](docs/livslangdsoptimering-68.md))
  - [x] 68.1 Jämförelseflaggor och tillstånd
  - [x] 68.2 Gemensamma uttryck och lagringar
  - [x] 68.3 Loopar och index
  - [x] 68.4 Precision och literaler
  - [x] 68.5 Integration och verifiering

- [x] 69. Återstående kodskillnad efter §68 (§69, [mätning](docs/kodskillnad-69.md))

- [x] 70. Synkad oscillator och deklarativa reglage (§70)

- [x] 71. Förstudie av datatyper, parametrar och deklarativa gränssnitt (§71, [analys](docs/parametrar-71.md))

- [x] 72. Automatiska reglage i noddialogen (§72)

- [x] 73. Typade parametrar och kontextberoende presentation (§73)

- [x] 74. Typade fabriksnoder (§74)

- [x] 75. Export av hundradelar och mätning med Crinkler (§75, [mätning](docs/hundradelar-75.md))

- [x] 76. Flyttbara nodfönster och publicerade nodgrupper i biblioteket (§76)

- [x] 77. Gemensam modulerad stereodelay (§77)

- [x] 78. Delay med Ms, Sync, Note och förberäknade längder (§78)

- [x] 79. Presets i nodens DSP-kod (§79)

- [x] 80. Gemensam Stereo In (§80)

- [x] 81. Inbyggda VM-instruktioner och dynamiska nodanrop (§81)

- [x] 82. DEC-dispatch utan hopptabell (§82)

- [x] 83. Strukturerad kodgenerering och skyddad VM-kod (§83, [mätning och arkitektur](docs/visitors-83.md))
  - [x] Gemensam ASM-struktur, AsmWriterVisitor och centralt layoutskydd
  - [x] Flytta VM, skriptkod, sequencer och packningspass till strukturerad ASM
  - [x] Gemensamma skriptpass och JIT-besökare
  - [x] Verifiera maskinkod, ingångar, ljud och storlek

- [x] 84. Lokala DSP-värden på x87-stacken (§84, [mätning](docs/x87-locals-84.md))

- [x] 85. Strict och Compact vid export (§85, [mätning](docs/export-precision-85.md))

- [x] 86. Kortlivade lokaler i Compact (§86, [mätning](docs/export-precision-85.md))

- [x] 87. Spara Float32 utan att lämna x87-stacken (§87, [mätning](docs/export-precision-85.md))

- [x] 88. Direkta minnesoperander i x87-aritmetik (§88, [mätning](docs/x87-memory-88.md))

- [x] 89. Exakt parameterkodning med steg 1/64 (§89, [mätning](docs/parameter-columns-89.md))

- [x] 90. Gemensam bas för normaliserade parametrar (§90, [mätning](docs/normalized-base-90.md))

- [x] 91. Delade parametriserade DSP-uttryck (§91, [mätning](docs/shared-expressions-91.md))

- [x] 92. Exponentiella parameterkolumner (§92, [mätning](docs/exponential-columns-92.md))

- [x] 93. Utvärdering av x87-precision (§93, [mätning](docs/x87-precision-93.md))

- [x] 94. Naturlig x87-precision i exporten (§94, [mätning](docs/natural-x87-94.md))

- [x] 95. Kompakta villkor och FCMOV (§95, [mätning](docs/x87-conditions-95.md))

- [x] 96. EBX-bas för globaler och konstanter (§96, [mätning](docs/compact-96-99.md))

- [x] 97. Heltalsoperationer och booleska uttryck (§97, [mätning](docs/compact-96-99.md))

- [x] 98. Kanoniska instruktioner och register (§98, [mätning](docs/compact-96-99.md))

- [x] 99. Gemensam nodprolog och registerskydd (§99, [mätning](docs/compact-96-99.md))

- [x] 100. Round down och kompakta matematikfunktioner (§100, [mätning](docs/math-100.md))

- [x] 101. Floatfas i fabriksoscillatorn (§101, [mätning](docs/osc-101.md))

- [x] 102. Frekvensordnade val i skriptnoder (§102, [mätning](docs/choices-102.md))

- [x] 103. Direkt heltalskod i skriptnoder (§103, [mätning](docs/integers-103.md))

- [x] 104. Intervallanalys för arrayindex (§104, [mätning](docs/bounds-104.md))

- [x] 105. Registeråteranvändning för heltal och index (§105, [mätning](docs/registers-105.md))

- [x] 106. Implicit slotadress i patchströmmen (§106, [mätning](docs/slots-106.md))

- [x] 107. Gemensam normalisering (§107)

- [x] 108. Cellformat med OFF 255 (§108)

- [x] 109. Skrivskyddade DSP-variabler (§109)

- [x] 110. Transport och låtkonstanter (§110)

- [x] 111. Note Track och Value Track (§111)

- [x] 112. Publicerade styrsignaler och Track Input (§112)

- [x] 113. Specialisering av transport och styrspår (§113)

- [x] 114. Storleksgranskning och onödig exportkod (§114)

- [x] 115. Floatfas i hela DSP-språket (§115)

- [x] 116. Kompakt spelare och implicit sektionsminne (§116)

- [x] 117. Kompakt fältordning och heltalsvägar i DSP (§117)

- [x] 118. Implicita adresser i patchströmmen (§118)

- [x] 119. Löpande bas för privat skriptminne (§119)

- [x] 120. Kompakt kod för loopar och vågformer (§120)

- [x] 121. Kortare loopar och säkra buffertindex (§121)

- [x] 122. Variabla heltalsloopar i DSP (§122)

- [x] 123. Instruktionsanalys av Crinklers storleksrapport (§123)

- [x] 124. Längre registerlivslängder i skriptad DSP (§124)

- [x] 125. Separata opkoder och operandkolumner (§125)

- [x] 126. Kompakt initiering av Win32-spelaren (§126)

- [x] 127. Kompakt sektions- och samplingsslinga för en röst (§127)

- [x] 128. Direkt arraypekare och kortare avstånd för små arrayer (§128)

- [x] 129. Temporära värden i DSP-loopar (§129)

- [ ] 130. Delade jämförelser över förgreningar (§130)
