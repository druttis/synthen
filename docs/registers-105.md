# Registeråteranvändning för heltal och index

Utgångspunkt 475f053, Fluxerator-shared 44,1 kHz. NASM 3.02 win32 och Crinkler 3.0b med tools/play.asm, FAST 64 1000 och HASHTRIES 1. Sektionsstorlekar avser spelarobjektet utan värd och BSS. Alla storlekar anges i byte.

## Lokala registerlivslängder

I Extended kan EAX behålla det skrivna heltalet för nästa läsning från samma adress. Vid läsning och skrivning med samma index kan även den stegade basen ligga kvar i EAX medan x87 beräknar värdet. När ett inre index använder EAX kan en yttre summa av två lokala heltal i stället beräknas efter värdet. Den efterföljande CMP återställer villkoret för gränskontrollen. Omskrivningen kräver att källorna är oförändrade och att uttrycket bara använder sina egna x87-värden.

Analysen gäller raka instruktionsföljder i skriptblock. Etiketter, anrop, delregisterskrivningar och okända sidoeffekter bryter beviset. Ingen registertilldelning över loopens bakåthopp. VMOP berörs inte.

| Direkt --export-asm | Före | Efter |
|---|---:|---:|
| DLL | 456 | 428 |
| Maskinkod | 2589 | 2561 |
| Data | 3796 | 3796 |
| EXE med ursprungliga sektioner | 3687 | 3677 |

## Packning med sökning

Med --pack-exe --optimize-calls --outline --size-budget 24 gav direkt heltalskopiering från array till lokal plats 3546 byte vid 152 byggen. Ytterligare fyra försök behöll x87-kopieringen och övrig registeråteranvändning. Den jämförelsen gäller endast när den tidigare väljarkoden eller literalpoolen redan ger en separat kandidat och kopieringen påverkar koden.

| Vinnande variant | Före | Efter |
|---|---:|---:|
| DLL | 455 | 430 |
| Maskinkod | 2665 | 2640 |
| Data | 3795 | 3795 |
| EXE | 3548 | 3545 |

Den minsta spelaren använder absoluta adresser, inline fract och delad exp2. Avståndet till den tidigare uppmätta 4klang-referensen på 2463 byte är 1082 byte.
