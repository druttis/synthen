# Kompakta villkor och FCMOV

Exportern använder samma regler för egna skriptnoder som för fabriksnoder. I Extended ligger höger operand i ST0 och vänster i ST1. FUCOMI följt av FCMOVNB för min eller FCMOVBE för max och FSTP ST1 tar sex byte. Lika tal väljer vänster operand, även för ±0. Vid NaN väljs höger för min och vänster för max. Därför kan resultatet avvika från editorn. JIT och den separata Float32-testreferensen är oförändrade.

I den strukturerade ASM-koden kan en efterföljande gränskontroll använda samma flaggor. Ett exempel med max och nollgräns är release i ENV.

```nasm
    fucomi st0, st1
    fcmovbe st0, st1
    fstp st1
    fstp dword [edx+0]
    ja .at40
```

Här jämförs värdet före begränsningen med noll. JA hoppar över avstängningen bara om värdet är positivt. Både exakt noll och ett steg under noll stänger av rösten. Motsvarande test efter min använder JB. Passet kräver samma gräns och en obruten beräkning på stacken. Alternativa ingångar och okända anrop blockerar det.

Gate och trigger är heltal med värdet noll eller ett. Vid en direkt jämförelse mot en fast etta eller nolla används CMP och ett villkorligt hopp. Regeln appliceras efter att kompilatorn har valt konstanter och tagit bort lokala mellanled. Därför fungerar den även när DSP-koden går via en lokal variabel. En varierande parameter eller etikett inne i mönstret blockerar den.

## Fluxerator-shared vid 44 100 Hz

Samma [mätmetod som i fas 94](natural-x87-94.md), bas 1dda72b. Storlek i byte. Rutinernas storlek mäts mellan respektive CODE-etikett och skip-etikett i snabbexporten.

| Mätning | Före | Efter |
|---|---:|---:|
| ENV | 358 | 303 |
| VCO | 495 | 467 |
| OUT | 214 | 186 |
| .text | 3 082 | 2 971 |
| .data | 3 824 | 3 824 |
| INSTANT | 4 052 | 4 029 |
| SLOW | 3 769 | 3 751 |
| Minsta EXE | 3 637 | 3 626 |

Snabbexporten innehåller elva FCMOV. Alla tre gränskontroller i ENV återanvänder flaggor. Ett separat prov utan det direkta gate-testet gav sju byte mer kod och samma minsta EXE-storlek. SLOW på enbart snabbexporten gav då 3 746 byte. Mindre maskinkod garanterar alltså ingen vinst vid varje enskild länkning.

Minsta EXE med --optimize-calls --outline --size-budget 24 gav 56 byggen och två helrenderingar. Vinnaren vm-loads-dec-inline-ret med datalayout och FAST 64 1000 innehöll alla elva FCMOV och det direkta gate-testet. Både referens och vinnare klarade renderingskontrollen. Ingen ljudlikhetsjämförelse.
