# Specialiserad sequencer och kort WinMM-värd

## Spelaren

Exportören väljer redan blockstorlek, indexbredd, röstkapacitet, slotstorlek och berörda historiktabeller per låt. Utan feedback kan räknaren ligga i EBP. Hela vägar för bland annat trigger, Global, fördröjda skick, delsteg i tempot och flera FX-lanes kan försvinna vid assembleringen.

`player.py` prövar några ytterligare förenklingar i den genererade NASM-koden.

- En enda fysisk röst per spår räcker för att använda spelarens befintliga enkelröstväg. Vid fler röster kan ett antal som är en tvåpotens använda en mask för att gå runt i kön.
- Utelämna hanteringen av explicit OFF endast när båda typerna av patternpooler är fullständigt kända och inga notfält är OFF. Ett nytt anslag släpper fortfarande den förra tonen.
- Ta bort onödiga skrivningar till FX-fält efter röstloopen. Följ alias och hopptabell till FX-rutiner, Global-lanes och de prefix som körs även på tysta spår. Behåll skrivningarna vid okända anrop. Själva effekterna körs till sista samplen.
- Kopiera ingående stereoparet med två `movsd` när ESI är ledigt efter spåren och de fördröjda skicken. Spara och återställ utpekaren EDI.

I den ordinarie exportören tar `src/export/specialize.rs` fram samma val direkt ur patternpoolerna och patcharnas instruktioner. Den granskar samtliga FX- och Global-lanes. Global-noder på spår får enligt grafvalideringen inte läsa röstfälten. Den korta kommentaren `; seq-options:` följer med vid byte av dispatch och används för att aktivera villkor i `sequencer.asm`. En äldre export som saknar kommentaren får ingen sådan kandidat. Exportera om låten för att pröva den.

## WinMM

`play-small.asm` använder samma cdecl-anrop och samma stereobuffert. Efter renderingen fungerar det gamla argumentets stackplats som plats för enhetshandtaget. ESI och EDI håller WAVEHDR respektive enheten mellan WinMM-anropen. WAVEHDR ligger före formatet så att formatet kan sluta utan utfyllnad.

Värden använder CALLBACK_NULL och kontrollerar WHDR_DONE efter varje Sleep(10). Det tar bort eventhanteringen och dess felväg, men väcker tråden regelbundet. Processen kan därför ligga kvar ett kort ögonblick efter sista samplen. En misslyckad öppning, förberedelse, skrivning, avregistrering eller stängning ger en felkod. Standardvärden finns kvar.

## Uppmätta byte

NASM win32 med samma låt via `-p`, Crinkler FAST, ORDERTRIES 1 och HASHTRIES 1. Varje cell visar summan av lagrade COFF-sektioner följd av hela packade EXE-filen inklusive importer och PE-header. BSS ingår inte i COFF-summan. Den korta värden reserverade åtta byte mindre BSS för båda låtarna.

| Underlag | Ursprunglig | Endast sequencer | Endast värd | Båda |
|---|---:|---:|---:|---:|
| Lokal song.asm | 3391 / 2098 | 3354 / 2082 | 3282 / 2043 | 3245 / 2025 |
| Glass-Harbor, compact-frequency | 7291 / 3384 | 7249 / 3373 | 7184 / 3339 | 7142 / 3320 |

Hela x87-renderingen var bitidentisk med respektive original före packning, 737 280 respektive 1 404 878 stereoramar. En separat 600 ms provton med låg nivå spelades via WinMM både i ordinarie och kort värd, byggda med rust-lld och Crinkler. Alla fyra processerna körde minst tonens längd och returnerade noll.

Kör `python -m unittest tools.size20.test_player` från projektroten. Ange vid behov sökvägen till exportören med `SYNTHEN_EXPORTER`. Sätt dessutom `SYNTHEN_PLAY_TEST=1` för WinMM-testet som spelar en låg provton och kontrollerar felretur för ogiltigt format.
