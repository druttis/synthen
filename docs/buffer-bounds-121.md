# Loopgräns och buffertindex i skriptade noder

Samma lokala Fluxerator-shared.json, Win32-spelare och packningsinställningar
som i [§120](dsp-size-120.md). Koden härleds från anrop och typade
operationer. Skript och projektdata är oförändrade.

| Byte | §120 | §121 |
|---|---:|---:|
| DLL-rutin | 364 | 333 |
| Maskinkod i låtobjektet | 2178 | 2147 |
| Patchström | 1337 | 1337 |
| Initierade data i låtobjektet | 3554 | 3554 |
| BSS i låtobjektet | 14338596 | 14338596 |
| Packad Win32-spelare | 3150 | 3126 |

Crinklers uppskattning av DLL-rutinens bidrag gick från 224,6 till
206,7 byte. För hela filen blev vinsten 24 byte.

## Ett test per varv

Varje anrop av den delade rutinen har antingen en eller åtta tappar.
Den tidigare loopen räknade alltid till åtta och testade antalet tappar
i början av varje varv. Nu prövas antalet bara vid bakåthoppet.

```nasm
.at116:
    inc dword [edx+0]
    mov al, [edx+0]
    cmp al, [esi+0]
    jb .at25
```

Detta gäller bara när varje gräns är positiv, ryms i en byte och är
högst den ursprungliga loopgränsen. Räknaren börjar på noll, ökar med
ett och får inte ha andra användare utanför loopen. Själva räknaren
förblir en dword. Vid gemensam konstant används en direkt jämförelse.
Det ursprungliga villkoret finns kvar under intervallanalysen.

## Olika bevis för läsning och skrivning

För en tabellstyrd bank av buffertar bevisar exportören att sista möjliga
bas plus maximal längd ryms i arrayen utan heltalsomslag. För DLL är
gränserna 59684 respektive 8 × 7460 = 59680 ord.

Skrivpositionen börjar icke-negativ. Positioner från längden och uppåt
återställs till noll före användning. Den enda skrivningen av ny position
sparar positionen plus ett, som högst den positiva tabellängden.
Det bevarar invarianten även nästa sample. Exportören räknar även
skrivningar utanför loopen och avstår vid osäkert startvärde, delning
eller alternativt kontrollflöde. Den verifierade buffertskrivningen
använder direkt `fstp`.

Läsningen har en separat modulerad förskjutning. Jämförelsen mot längden
ger en övre gräns. En negativ förskjutning kan ge ett giltigt totalt
index. Därför testas summans tecken direkt efter additionen.

```nasm
    mov eax, [edx-8]
    cmp eax, [edx-20]
    jge .miss83
    add eax, [edx-12]
    js .miss83
    add eax, ebp
    fld dword [edi+eax*4+0]
    jmp .read83
.miss83:
    fldz
.read83:
```

Båda grenarna till noll delar kod. Vid osäkerhet behålls den vanliga
osignerade kontrollen mot arraystorleken.

## Storleksprov

Isolerade ASM-prov på §120:s vinnare, utan helrendering.

| Ändring | Maskinkod | EXE |
|---|---:|---:|
| Enbart flyttad loopgräns, dword-jämförelse | 2169 | 3135 |
| Enbart bevisad skrivning | 2169 | 3137 |
| Enbart teckenkontroll av läsindex | 2173 | 3147 |
| Teckenkontroll och delad nollväg | 2166 | 3148 |
| Alla tre med gränsen i AL | 2147 | 3127 |
| Alla tre med räknarens lågbyte i AL | 2147 | 3126 |
| Dessutom behålla position och läsindex i EAX | 2132 | 3134 |

Sista provet gav mer packad kod och infördes inte. I ett tidigt
helbygge blockerade det nya hoppet `js` både fältsortering och delad
normaliseringsbas. Det gav 3182 byte. Båda passen känner nu igen det
lokala hoppet och sorteringen flyttar även operandbyten i `cmp al,[esi+n]`.

## Verifiering

Kör `--pack-exe Fluxerator/Fluxerator-shared.json result.exe --crinkler <sökväg> --size-budget 24 --optimize-calls --outline`.
NASM 3.02 och Crinkler 3.0b. Ordinarie vinnare
`vm-cursor-mono-dec-inline-ret+data+data-FAST-64-1000` med HASHTRIES 1.
182 byggen och två godkända helrenderingar enligt §94. Återbygget med
Crinkler-rapport gav en byteidentisk EXE.
Separata länkprov med HASHTRIES 25 och ORDERTRIES 2000 gav FAST 3124,
SLOW 3122 och VERYSLOW 3119 byte. Dessa ingår inte i standardsökningen.

Syntetiska Win32-prov täcker bland annat gränserna 0, 1, 128, 255 och
256, extra skrivningar till positionsarrayen och negativa delindex
som hamnar på olika sidor om buffertens nedre gräns.
