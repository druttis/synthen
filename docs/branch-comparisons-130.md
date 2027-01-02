# Delade jämförelser över förgreningar

**Fluxerator-shared stannar på 3 057 byte.** Av 52 byggen vann
[basen från §129](loop-temporaries-129.md). Bästa nya alternativet
`split-live-clear` blev 3 060 byte. Försöken ligger i den separata
mätvägen. Ordinarie export och dess sökbudget är oförändrade.

## Var vinsten försvinner

I VCO börjar tre vågformsgrenar med samma två laddningar och
samma jämförelse. Med `split-live-clear` stannar värdena på x87
efter skrivning. Ett enda `fucomip` avgör vilken av två korta
kedjor av vågformsval som körs. Varje uttryck förekommer en gång.
VCO krymper från 345 till 327 råbyte. Ytterligare tre byte
försvinner när stereoutgången nollställs med x87.

Crinklers rapport för den länkade spelaren ger följande fördelning.
Endast den sista raden är en uppmätt filstorlek. Övriga rader är
uppskattade bidrag i byte, avrundade efter summering.

| Del | Bas | split-live-clear | Skillnad |
|---|---:|---:|---:|
| Kod inklusive värd | 1 449,45 | 1 445,10 | −4,35 |
| Därav VCO | 185,91 | 181,43 | −4,48 |
| Initierade data | 1 252,07 | 1 258,73 | +6,66 |
| Därav patchström | 758,78 | 764,35 | +5,56 |
| Utanför rapportens fördelning | 355,48 | 356,17 | +0,69 |
| **EXE** | **3 057** | **3 060** | **+3** |

Alla 1 337 byte från `patches_data` fram till `patches_end` är
identiska. I basen kommer `.sd5` före `.sd3` och patchströmmen
börjar 17 byte in i dataområdet. I försöket kommer `.sd3` först
av dessa två och patchströmmen börjar på offset 32. Länkade data
inklusive värd, importer och utfyllnad ökar från 3 622 till 3 624
råbyte. Även med samma sektionsordning kan rapportens kostnader
variera. Exempelvis ligger patchströmmen i `base-clear` på samma
offset som i basen men tillskrivs 763,64 byte. Sektionsordningen
ensam förklarar alltså inte skillnaden.

Som kontroll med samma nollställning går `base-clear` från
3 064 till 3 060 byte med `split-live-clear`. Kombinationen
förlorar fortfarande mot den tidigare vinnaren.

## Alla mätningar

Lokal Fluxerator-shared, 44 100 Hz, 14 spår, OFF 255.
Alla Win32-objekt utan uppspelningskod har 3 554 byte initierade
data och 14 338 600 byte BSS. Kolumnerna `.text`, VCO och VCO ≈
gäller grundlayouten i respektive rad. VCO ≈ är det uppskattade
bidraget i den länkade spelaren från `CODE_4K_VCO_node` till och
med första `ret`. Övriga VCO- och `.text`-mått är råbyte.
De fyra sista kolumnerna visar faktisk EXE inklusive `tools/play.asm`.

| Försök | .text | VCO | VCO ≈ | Grund | clear | far | plain |
|---|---:|---:|---:|---:|---:|---:|---:|
| `base` | 1970 | 345 | 185,91 | **3057** | 3064 | 3071 | 3064 |
| `loads` | 1958 | 333 | 186,61 | 3067 | 3066 | 3069 | 3072 |
| `live` | 1952 | 327 | 184,23 | 3068 | 3068 | 3066 | 3066 |
| `flags` | 1954 | 329 | 189,38 | 3071 | 3069 | 3066 | 3073 |
| `both` | 1948 | 323 | 187,37 | 3071 | 3066 | 3071 | 3074 |
| `saved` | 1958 | 333 | 192,87 | 3074 | 3070 | 3075 | 3073 |
| `saved-live` | 1952 | 327 | 190,60 | 3070 | 3069 | 3075 | 3073 |
| `stack` | 1954 | 329 | 189,62 | 3073 | 3071 | 3066 | 3073 |
| `stack-live` | 1948 | 323 | 187,25 | 3071 | 3066 | 3071 | 3074 |
| `split` | 1958 | 333 | 184,98 | 3067 | 3067 | 3074 | 3071 |
| `split-live` | 1952 | 327 | 181,73 | 3064 | **3060** | 3065 | 3063 |
| `reverse` | 1958 | 333 | 183,57 | 3065 | 3065 | 3069 | 3066 |
| `reverse-live` | 1952 | 327 | 182,50 | 3066 | 3068 | 3066 | 3062 |

Grundlayouten använder närliggande spårposter och nollställer
stereoutgången med heltal. `clear` använder x87 för nollställningen.
`far` använder också x87 och flyttar spårposterna efter röstminnet.
`plain` flyttar bara spårposterna. I samma ordning ändras `.text`
med 0, −3, +2 och +5 byte från tabellens värde. VCO:s råstorlek
är densamma inom varje rad.

- `loads` flyttar båda laddningarna före första parametertestet.
  `live` byter de föregående skrivningarna från `fstp` till `fst`
  och slipper även dessa två laddningar. Båda behåller jämförelsen
  i varje gren.
- `flags` flyttar också jämförelsen och använder `lahf` och `sahf`
  eftersom `test` skriver över flaggorna. `both` kombinerar detta
  med `live`. Om AH kan vara levande sparas EAX runt valet.
  `saved` tvingar detta även när registret är ledigt.
- `stack` sparar flaggorna med `pushfd` och återställer dem med
  `popfd` på precis en väg.
- `split` gör jämförelsen före parametervalet. `reverse` byter
  ordning på halvorna med komplementhoppet `jae` i stället för `jb`.
  Även oordnade värden väljer motsvarande gren. Suffixet `-live`
  kombinerar respektive metod med kvarhållna x87-värden.

## Avgränsning och verifiering

Passet arbetar med strukturerade instruktioner i skriptblock med
full optimering. Bara lokala skalärer på fyrabytegränser i samma ordning
får delas. Varje väg genom parametertesterna ska nå exakt en kopia
av jämförelsen. Externa ingångar och fall genom föregående gren
utesluts. När besluten byter ordning krävs raka uttryck med ett
gemensamt slut där tidigare flaggor är döda.

Skrivningar till synligt tillstånd finns kvar. Vid kvarhållna värden
krävs två separata platser, rak kod och en andra beräkning som
behöver ett enda x87-register. Originalets två laddningar bevisar
att båda värdena får plats. Jämförelsen kan då använda utökad
mellanprecision enligt §94.

Återskapa försöket med [kommandona från §128](array-addressing-128.md#upprepa-försöket)
och testnamnet `measure_branch_comparisons` i en tom mätkatalog.
NASM 3.02, Crinkler 3.0b och Windows SDK 10.0.26100.0 um/x86 användes.
Alla länkar körde `/COMPMODE:FAST /HASHTRIES:1 /HASHSIZE:64 /ORDERTRIES:1000`.
För rapportmåtten används [rapportläsaren](../tools/crinkler_report.py)
och `units(start, slut) / (8 * precision)` med exklusivt slut.

Alla 52 ASM-filer återskapades byte för byte efter de sista
skyddskontrollerna. Basens ASM och återbyggda EXE matchade
§129. EXE har SHA-256
`318dd219256303a1a5edb377ad2f8f8bceebbc6afd8271d9b30e5b1a24db49a0`.
Med `tests/support/render.asm` klarade vinnaren två helrenderingar
i samma process inklusive anropskontrakt, gränser och återstart.
PCM för 5 968 421 stereosampel matchade §129 med SHA-256
`0e2c73b068a8a4d58fb5ff31d6e8af7305388a030ed64f63d40b450f3795386d`.

På Windows kör `cargo test --locked --release --test branch_comparisons -- --include-ignored`
för upprepade renderingar mot ett oberoende facit med sex instanser
i tre spår, skilda jämförelser, ±0 och NaN. Inga låtfiler behövs.
