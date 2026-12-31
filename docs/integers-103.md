# Direkt heltalskod i skriptnoder

Jämförelsen gäller Fluxerator-shared vid 44,1 kHz mot beec1f7. NASM 3.02, win32 och Crinkler 3.0b med samma tools/play.asm, HASHTRIES 1, FAST 64 1000. COFF-siffrorna utesluter värd och BSS.

| Direkt --export-asm | Före | Efter | Sparat |
|---|---:|---:|---:|
| Maskinkod | 2684 | 2630 | 54 |
| Initierade data | 3808 | 3796 | 12 |
| EXE med FAST och ursprungliga sektioner | 3699 | 3696 | 3 |

## Kodval

Den gemensamma DLL-rutinen jämför en lokal räknare med en instansgräns utan att belasta signalstacken.

```nasm
    movsx eax, byte [esi+5]
    cmp [edx+0], eax
    jge .at116
```

Samma regel väljer MOVZX för osignerade byte. En heltalsprodukt med fast faktor kan använda IMUL med minnesoperand och omedelbart värde. När vänsterledet också är destination kan ADD och SUB skriva direkt till minnet. En arrayläsning med fast layout kan använda EAX direkt för lokalt index eller summan av två lokala index. Den vanliga osignerade gränskontrollen och nollvärdet vid miss finns kvar.

Blandade lagringsvägar, inre hoppmål och okända adresser behåller den ordinarie vägen. Det här är lokala regler för kompletta uttryck. De håller inte register levande genom hela loopar.

## Packning med sökning

Med --pack-exe --optimize-calls --outline --size-budget 24 gav 152 byggen och två godkända helrenderingar 3559 byte mot 3568 tidigare. Inga byggen misslyckades. Kontrollen enligt §94 kräver inte bitidentisk PCM. Den första versionen utan direktindex, IMUL med tre operander och direkt minnesaritmetik gav 3573 byte.

Vinnaren vm-math-absolute-legacy-11-dec-inline-ret+data-FAST-64-1000 använder tidigare väljarkod och literalpool med ny heltalskod. Både fract och exp2 ligger inline. Tidigare vinnare delade exp2. Därför ändras också storleken på rutiner utan nya heltalsuttryck.

| Vinnande variant | Före | Efter |
|---|---:|---:|
| DLL | 557 | 496 |
| VCO | 418 | 433 |
| ENV | 282 | 337 |
| All maskinkod | 2760 | 2748 |
| Initierade data | 3807 | 3795 |
| Packad EXE | 3568 | 3559 |

Till den tidigare uppmätta 4klang-referensen på 2463 byte återstår 1096 byte.
