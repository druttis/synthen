# Maskinkod i editorn

Bygg med `cargo build --release --locked` på Windows x64. Starta `target/release/synthen.exe` som vanligt. Maskinkoden genereras i minnet. Ingen extern kompilator behövs när editorn körs.

## Under uppspelning

- När en graf är validerad skickas dess program till en bakgrundstråd. Referens-VM kan börja spela direkt. På stora projekt kan de första buffertarna därför vara långsammare.
- Vid varje buffertgräns läser spelaren vilken kod som har blivit klar. Varje färdig nod kan byta motor med samma ton, arrayinnehåll, slumptillstånd och projektminne.
- Reglage går till aktiva instanser. Omkoppling av grafen eller ändrad DSP-källa kan bygga om grafen och starta om ljudet.
- På andra plattformar används VM. Om en nod inte kan kompileras fortsätter den i VM. Sätt miljövariabeln `SYNTHEN_VM=1` före start för att tvinga hela programmet till VM. Starta en ny process utan variabeln för att återgå till JIT.

## Implementation

Grafen förbereder portlistor, kabelgrupper och utgångar en gång. En ensam kabel läser direkt från källan. Vid flera kablar bevaras summeringsordningen. Varje röst har en sammanhängande bank med typade värden, inklusive delayminne. Parametrar läses ur banken och tempo från körmiljön.

Cranelift sänker den typade mellanrepresentationen till en funktion per nod. Temporära värden blir SSA-värden. Index kontrolleras även för projektminne. Vissa operationer, exempelvis fasomvandling och sinus, använder samma Rust-beräkningar som referensen. Pre, Voice och Post behåller sin körordning. Ingen maskinkod sparas i JSON eller skickas till Win32-exporten.

Bakgrundstråden äger de körbara modulerna. Identiska nodprogram delar kod medan de används. När sista referensen försvinner kan tråden frigöra modulen. Arbetskön rymmer 256 jobb och ett jobb får expandera till högst 16 384 IR-instruktioner. Gränserna gäller kompilatorns arbetsmängd. Maskinkodens storlek ingår inte i optimeringsmålet.

## Reproducera belastningsprovet

Kör i PowerShell från projektroten. Använd separata processer så att slumptillståndet startar lika. Välj en lokal låt, exempelvis `demos/songs/asunostra.json` om den finns. Den medföljande `demos/songs/Soundboard.json` fungerar också.

```powershell
$env:SYNTHEN_BENCH_SONG = "$env:SYNTHEN_DEMO_DIR/songs/asunostra.json"
$env:SYNTHEN_VM = '1'
cargo test --release --locked --bin synthen editor_buffer_deadlines -- --ignored --nocapture
Remove-Item Env:SYNTHEN_VM
cargo test --release --locked --bin synthen editor_buffer_deadlines -- --ignored --nocapture
Remove-Item Env:SYNTHEN_BENCH_SONG
```

Testet väntar på färdig kod och kör editorns ljudväg med 256 stereoramar per anrop. Sista bufferten fylls till nästa loop. Jämför PCM-kontrollsummorna och hur ofta beräkningen överskrider ljudbuffertens speltid. Testet mäter processorns arbete utan ljudenhet, MIDI, fönsterritning eller samtidiga redigeringar. En ljuddrivrutin kan ha andra buffertstorlekar och schemaläggningsfördröjningar.

## Mätning 27 december 2026

Windows x64, Intel Core i5-14400F, release med Rust 1.100.1. Lokala asunostra med 11 spår, Pre och 10 FX-lanes. Vid 48 kHz motsvarar 256 ramar 5,3333 ms. Samma färdigbyggda testprogram kördes tre gånger i följd utan samtidig kompilering.

| Motor | Hela låten | Medel | p99 | Max | Över tidsgränsen av 18 838 |
|---|---:|---:|---:|---:|---:|
| JIT | 7,013 s | 0,3723 ms | 0,6147 ms | 5,2592 ms | 0 |
| VM | 97,378 s | 5,1692 ms | 8,2370 ms | 21,1676 ms | 8 941 |
| JIT | 6,822 s | 0,3621 ms | 0,6125 ms | 4,3595 ms | 0 |

Alla tre körningar gav PCM-kontrollsumman `ffbe786cfb92ac66`. JIT-processerna hade vardera 26 kompilerade program inklusive förhandslyssning. En tidigare körning under varierande systemlast gav 14 sena JIT-buffertar. Mätningen säger därför inget säkert om en viss ljudenhet eller om hur mycket annat arbete datorn klarar samtidigt.

Lokal låtfil, SHA-256 `7d24fba6f3f42f95942d4fb8ec2a3af09a9f88ab77b228efdab33563a8846e74`.

## När effekter fortsätter arbeta i tystnad

Filter och återkopplade delaylinjer kan fastna på de allra minsta flyttalen. I editorn ersätter VM och JIT subnormala f32-värden med teckenbevarad noll i lagrat DSP-tillstånd, nodutgångar och återläst ljud. Vanliga tal och reglage behålls. Skyddet ändrar varken CPU:ns flyttalsläge eller Win32-exporten. Enskilda mellanresultat kan fortfarande bli subnormala under avklingningen.

För att prova en lokal FX-patch med en halvskalig impuls och 90 sekunders avklingning vid 48 kHz, kör följande i PowerShell.

```powershell
$env:SYNTHEN_BENCH_FX = "$env:SYNTHEN_DEMO_DIR/songs/song3.json"
cargo test --release --locked --bin synthen effect_tail -- --ignored --nocapture
Remove-Item Env:SYNTHEN_BENCH_FX
```

I det lokala provet med filter, flanger och reverb innehöll alla utgångssampel under de sista 18 sekunderna subnormala tal före ändringen. Efteråt var utgången exakt noll under samma intervall. JIT gick från 265–308 till 37–38 mikrosekunder per 256 ramar i medel per sexsekundersfönster. De första 42 sekunderna gav samma PCM-kontrollsumma före och efter ändringen. VM och JIT med skydd gav samma kontrollsumma för hela provet.
