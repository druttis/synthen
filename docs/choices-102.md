# Frekvensordnade val i skriptnoder

Jämförelsen utgår från a5e099f. Fem spår med en gemensam noddefinition och separata instansvärden använder samma upplägg som i `tests/countdown_choices.rs`. För Osc användes samma väljare och utgång med testets namn. Före och efter använder respektive fabriksdefinition. Sinus, såg och fyrkant förekommer 1, 1 och 3 gånger. Fyrkant får därför ID 1. Det andra skriptet har heltalsfallen 2, 7 och 9 samt default.

NASM 3.02, win32, dec-inline-ret, Extended. Sektionsstorlekar gäller spelarobjektet. EXE gäller tools/play.asm med Crinkler 3.0b, HASHTRIES 1. FAST använder HASHSIZE 64 och ORDERTRIES 1000, SLOW 64 och 0, INSTANT 4 med standardvärde för ORDERTRIES. Alla tal är byte.

| Fall | .text | .data | FAST | SLOW | INSTANT |
|---|---:|---:|---:|---:|---:|
| Enkel oscillator | 610 → 599 | 50 → 42 | 1043 → 1028 | 1046 → 1030 | 1085 → 1065 |
| Fabriks-Osc | 721 → 697 | 70 → 62 | 1127 → 1100 | 1133 → 1101 | 1178 → 1148 |
| Heltal med default | 586 → 578 | 50 → 50 | 1023 → 1012 | 1025 → 1014 |
| Startpatch, --export-demo | 950 → 948 | 87 → 87 | 1303 → 1308 | — | — |
| Fluxerator-shared, --export-asm | 2688 → 2684 | 3816 → 3808 | 3706 → 3699 | — | — |

I den enkla oscillatorn ligger fasen kvar på stacken efter FST. MOVZX läser väljarbyten en gång. DEC EAX och JNZ väljer gren. Den sista grenen behöver inget test. Sinus använder FLDPI, FADD ST0, ST0, FMULP ST1, ST0 och FSIN. Vid gemensam fortsättning eller registerberoenden kan direkt RET utebli.

## Packning med sökning

För Fluxerator-shared användes `--pack-exe` med `--optimize-calls --outline --size-budget 24`. Med enbart den nya kodningen blev minsta filen 3579 byte. Fyra ytterligare försök med tidigare väljarkod och literalpool gav 3575, 3573, 3568 respektive 3571 byte. Den minsta är tre byte mindre än föregående fas (3571 byte). Dessa försök gäller sammanhållen ström, gemensam prolog, inline-dispatch med RET, datalayout och FAST 64 1000. De återställer inte äldre DSP-källor. Sökningen är begränsad och ger ingen garanti att varje låt blir mindre.
