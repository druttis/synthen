# Temporära värden i DSP-loopar

**Fluxerator-shared går från 3 067 till 3 057 byte** med Crinkler.
Vinnaren `edi-clean-x87` sparar 14 byte maskinkod i DLL, från 273
till 259. Resten av den genererade koden, initierade data och BSS
är oförändrade mot [§128](array-addressing-128.md).

## Vad som försvinner

- EDI pekar på röstminnet tills EDX har fått sin basadress. När
  inga fler instruktioner behöver EDI sparas det en gång runt
  loopen och används som räknare och skalat arrayindex. EBX
  fortsätter att adressera konstanter.
- Sista skrivningen av ett ökat heltal kan använda EAX direkt.
  På båda vägarna ut ur testet är dess tidigare värde dött.
  Därmed försvinner även ett par `push ecx` och `pop ecx` per varv.
- En privat heltalsskrivning utan läsare försvinner.
- En kopia av ett flyttal stannar på x87-stacken tills den
  multipliceras med nästa faktor. Den efterföljande laddningen
  i originalet visar att stacken redan har plats för två värden
  ovanför de inkommande signalerna.

Så här ser sista arrayskrivningen och looptestet ut i vinnaren.

```nasm
    mov eax, [edx-4]
    inc eax
    mov [ebp+edi*4+32], eax
.at116:
    inc edi
    mov eax, edi
    cmp al, [esi+0]
    jb .at25
    pop edi
```

Privata platser identifieras före valet av VM-instruktioner så att
även deras läsningar och skrivningar räknas. ACTIVE, Global och andra
anrop utesluter delade platser. Offset räknas från den faktiska
basen före omsortering av operandbyte och måste gälla i alla
instanser. Skript med lagring i normaliseringsspegeln undantas.

Passet arbetar med strukturerade instruktioner i en skriptrutin
med en sluten loop. Det avstår vid exempelvis ytterligare ingångar,
okända anrop, osäkra adressformer eller levande register som behövs
för omskrivningen. En läsning från föregående sample räcker för att
utesluta den berörda kopian. Arrayer, ordning på synliga skrivningar,
kontroller av index och VMOP lämnas intakta.

## Mätning

Lokal Fluxerator-shared, 44 100 Hz, 14 spår, OFF 255.
Alla 33 Win32-objekt innehåller 3 554 byte initierade data och
14 338 600 byte BSS utan uppspelningskoden i `tools/play.asm`. Basens ASM och
EXE matchar §128 byte för byte. `.text` och DLL är råbyte utan värd.
DLL ≈ är Crinklers uppskattning för `CODE_4K_DLL_node` i spelaren.
EXE är filstorleken med uppspelningskoden. Den packade storleken beror
även på instruktionerna runt DLL. Exempelvis ger `tail-x87-clear`
minst råkod men en 13 byte större fil än vinnaren.

| Variant | .text | DLL | DLL ≈ | EXE |
|---|---:|---:|---:|---:|
| base | 1984 | 273 | 192,04 | 3 067 |
| dead | 1981 | 270 | 191,30 | 3 072 |
| counter | 1984 | 273 | 194,92 | 3 075 |
| operand | 1981 | 270 | 193,72 | 3 075 |
| integer | 1978 | 267 | 198,56 | 3 082 |
| x87 | 1982 | 271 | 191,02 | 3 069 |
| both | 1976 | 265 | 195,91 | 3 081 |
| index | 1974 | 263 | 198,24 | 3 076 |
| full | 1972 | 261 | 195,14 | 3 078 |
| tail | 1970 | 259 | 189,18 | 3 066 |
| tail-x87 | 1968 | 257 | 188,30 | 3 073 |
| edi | 1975 | 264 | 189,66 | 3 061 |
| edi-x87 | 1973 | 262 | 187,79 | 3 069 |
| edi-clean | 1972 | 261 | 188,35 | 3 067 |
| edi-clean-x87 | 1970 | 259 | 185,61 | **3 057** |
| tail-clear | 1967 | 259 | 190,50 | 3 074 |
| tail-far | 1972 | 259 | 191,11 | 3 072 |
| tail-plain | 1975 | 259 | 190,26 | 3 067 |
| tail-x87-clear | 1965 | 257 | 189,19 | 3 070 |
| tail-x87-far | 1970 | 257 | 189,38 | 3 075 |
| tail-x87-plain | 1973 | 257 | 189,77 | 3 072 |
| edi-clear | 1972 | 264 | 190,30 | 3 066 |
| edi-far | 1977 | 264 | 189,67 | 3 072 |
| edi-plain | 1980 | 264 | 188,88 | 3 075 |
| edi-x87-clear | 1970 | 262 | 188,02 | 3 065 |
| edi-x87-far | 1975 | 262 | 188,31 | 3 064 |
| edi-x87-plain | 1978 | 262 | 187,58 | 3 071 |
| edi-clean-clear | 1969 | 261 | 188,11 | 3 068 |
| edi-clean-far | 1974 | 261 | 188,77 | 3 072 |
| edi-clean-plain | 1977 | 261 | 188,35 | 3 068 |
| edi-clean-x87-clear | 1967 | 259 | 185,86 | 3 064 |
| edi-clean-x87-far | 1972 | 259 | 186,61 | 3 071 |
| edi-clean-x87-plain | 1975 | 259 | 185,75 | 3 064 |

- `dead` tar bort den olästa heltalsskrivningen. `counter` använder
  EBX som räknare och läser en literal med absolut adress.
  `operand` låter EDI hålla ett upprepat jämförelsevärde.
  `integer` kombinerar dessa tre. `x87` provar enbart flyttalskopian
  och `both` kombinerar den med `integer`.
- `index` bygger vidare på `integer` med direkt skalat index.
  `full` lägger till flyttalskopian. `tail` bygger på `index`
  och använder EAX för sista arrayskrivningen.
- `edi` prövar direkt index och sista skrivningen med EDI som
  räknare. Jämförelsevärdet ligger kvar i minnet. `clean` tar även
  bort den olästa skrivningen. Suffixet `x87` lägger till flyttalskopian.
- Suffixen `clear`, `far` och `plain` testar övriga kombinationer av
  utgångsnollställning och spårplacering från §127–128. `clear`
  använder x87 för nollställningen. `far` gör samma sak och flyttar
  spårposterna efter röstminnet. `plain` flyttar bara spårposterna.

## Upprepa försöket

Följ [mätkommandona i §128](array-addressing-128.md#upprepa-försöket)
med en ny tom katalog i `SYNTHEN_BENCH_OUTPUT` och ersätt testnamnet
med `measure_loop_temporaries`. Samma NASM 3.02, Crinkler 3.0b,
Windows SDK 10.0.26100.0 um/x86 och länkval användes i hela serien.

```text
/COMPMODE:FAST /HASHTRIES:1 /HASHSIZE:64 /ORDERTRIES:1000
```

De syntetiska testerna behöver ingen låtfil. På Windows kör
`cargo test --locked --release --test loop_temporaries -- --include-ignored`
för att även jämföra alla varianter med ett oberoende facit med och
utan återkoppling över samplegränsen.

## Verifiering

Bara `edi-clean-x87` läggs till i den ordinarie Extended-sökningen,
och bara när den ändrar den befintliga arraykandidaten. Båda använder
den kompakta spelaren för en röst och §128:s direkta arraypekare.
Ordinarie packning med `--size-budget 24 --optimize-calls --outline`
gav 174 byggen och två renderingar. Bygge 157 var basen på 3 067 byte
och bygge 158 var vinnaren på 3 057 byte,
`vm-math-legacy-mono-loop-dec-inline-ret+data-FAST-64-1000`.
Det extra försöket tog platsen för `vm-math-absolute-legacy-10`
som kostade 3 439 byte i §128. Sökningen garanterar inget globalt minimum.

Vinnarens ASM matchade `edi-clean-x87`. Efter omstrukturering av
mätinställningarna gav alla 33 varianterna byteidentisk ASM jämfört
med mätserien. Ett separat återbygge med NASM och Crinkler gav
samma EXE med SHA-256
`318dd219256303a1a5edb377ad2f8f8bceebbc6afd8271d9b30e5b1a24db49a0`.

Vinnaren länkades även med `tests/support/render.asm`,
`/SUBSYSTEM:CONSOLE /ENTRY:test_start` och samma packningsflaggor.
Två helrenderingar i samma process klarade anropskontrakt, gränser och
återstart. Alla 5 968 421 stereosampel var ändliga och signalen skild
från tystnad. PCM-strömmen matchade §128 med SHA-256
`0e2c73b068a8a4d58fb5ff31d6e8af7305388a030ed64f63d40b450f3795386d`.
