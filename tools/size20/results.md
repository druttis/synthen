# Mätprotokoll för Win32-spelaren

NASM 3.02, Crinkler 3.0b FAST, ORDERTRIES och HASHTRIES 1. Slumpfrö 20 för sökningen. En tidsmätning efter uppvärmning, med andra processer på datorn. Byggtid avser NASM och länkning. Tiderna är vägledande. Alla angivna alternativ gav samma PCM som respektive referens. Storlek anges i byte utan BSS, tid i ms. Se [metod](README.md).

## song

Indata b8e569382f88b8ece761e8e634da828db108b1836986e19ce1aa6cea38d0c7cc. Budget för kombinationer 24. Vinnare direct-registers+host+literal-value.

| Variant | COFF-data och kod | EXE | Skillnad | Bygge | Rendering |
|---|---:|---:|---:|---:|---:|
| original | 3391 | 2098 | +0 | 10675.3 | 1933.82 |
| literal-value | 3391 | 2092 | -6 | 2513.0 | 1441.667 |
| literal-use | 3391 | 2099 | +1 | 5491.9 | 2835.641 |
| tables | 3391 | 2099 | +1 | 2182.0 | 1416.619 |
| nodes | 3391 | 2103 | +5 | 3575.5 | 1702.507 |
| node-length | 3385 | 2099 | +1 | 7612.9 | 1435.123 |
| helper | 3391 | 2098 | +0 | 3692.7 | 2085.218 |
| dispatch | 3390 | 2101 | +3 | 2723.8 | 1582.495 |
| active-reg | 3391 | 2098 | +0 | 361.7 | 1313.638 |
| player | 3354 | 2082 | -16 | 668.7 | 744.911 |
| interval | 3418 | 2141 | +43 | 397.1 | 700.078 |
| rle | 3422 | 2135 | +37 | 354.5 | 717.988 |
| subsequence | 3407 | 2137 | +39 | 316.7 | 755.013 |
| host | 3282 | 2043 | -55 | 340.1 | 808.068 |
| stack | 3233 | 2098 | +0 | 469.7 | 745.386 |
| math | 3385 | 2097 | -1 | 538.9 | 702.464 |
| direct | 4532 | 2069 | -29 | 393.9 | 693.836 |
| direct-stack | 4306 | 2079 | -19 | 372.8 | 693.59 |
| direct-registers | 4386 | 2039 | -59 | 426.9 | 785.336 |
| direct-all | 4158 | 2050 | -48 | 567.8 | 705.497 |
| direct-registers+host | 4277 | 1985 | -113 | 442.7 | 713.756 |
| host+player | 3245 | 2025 | -73 | 301.9 | 688.329 |
| direct-all+host | 4049 | 1993 | -105 | 357.5 | 674.508 |
| direct+host | 4423 | 2009 | -89 | 360.6 | 765.881 |
| direct-registers+player | 4371 | 2035 | -63 | 707.4 | 768.971 |
| host+literal-use | 3282 | 2042 | -56 | 579.3 | 725.076 |
| direct-all+player | 4143 | 2047 | -51 | 385.8 | 726.266 |
| direct+player | 4517 | 2058 | -40 | 372.6 | 683.556 |
| direct-registers+tables | 4386 | 2042 | -56 | 384.9 | 715.431 |
| host+node-length | 3276 | 2043 | -55 | 306.0 | 741.324 |
| direct-all+tables | 4158 | 2053 | -45 | 635.8 | 756.947 |
| direct+literal-use | 4532 | 2069 | -29 | 755.1 | 696.671 |
| direct-registers+host+player | 4262 | 1981 | -117 | 524.9 | 695.967 |
| direct-all+host+player | 4034 | 1988 | -110 | 344.0 | 672.272 |
| direct+host+player | 4408 | 2000 | -98 | 369.0 | 686.794 |
| host+player+literal-use | 3245 | 2026 | -72 | 310.9 | 748.449 |
| direct-registers+host+literal-value | 4277 | 1977 | -121 | 536.5 | 796.654 |
| direct-all+host+literal-value | 4049 | 1988 | -110 | 353.2 | 687.111 |
| direct+host+tables | 4423 | 2010 | -88 | 354.9 | 696.387 |
| host+player+tables | 3245 | 2026 | -72 | 314.2 | 741.618 |
| direct-registers+host+tables | 4277 | 1984 | -114 | 358.7 | 669.462 |
| direct-all+host+tables | 4049 | 1994 | -104 | 375.6 | 666.881 |
| direct+host+literal-use | 4423 | 2009 | -89 | 356.5 | 663.874 |
| host+player+literal-value | 3245 | 2024 | -74 | 306.5 | 682.418 |

## glass

Indata e0cc94831e079d3b96e5c12b842328ccf5ecc705c50de9de68e6a5689a8dbbea. Budget för kombinationer 12. Vinnare host+dispatch+player.

| Variant | COFF-data och kod | EXE | Skillnad | Bygge | Rendering |
|---|---:|---:|---:|---:|---:|
| original | 7291 | 3384 | +0 | 11482.3 | 3433.001 |
| literal-value | 7291 | 3384 | +0 | 6435.0 | 3408.128 |
| literal-use | 7291 | 3390 | +6 | 6526.5 | 3144.773 |
| tables | 7291 | 3383 | -1 | 9813.6 | 4086.422 |
| nodes | 7291 | 3396 | +12 | 744.7 | 1597.579 |
| node-length | 7279 | 3388 | +4 | 525.8 | 1711.978 |
| helper | 7281 | 3386 | +2 | 544.6 | 1747.826 |
| dispatch | 7290 | 3386 | +2 | 1164.0 | 1571.968 |
| active-reg | 7291 | 3384 | +0 | 538.9 | 1593.979 |
| player | 7249 | 3373 | -11 | 482.3 | 1744.729 |
| interval | 7347 | 3506 | +122 | 813.2 | 1672.685 |
| velocity | 7318 | 3431 | +47 | 625.8 | 1543.225 |
| split | 7296 | 3394 | +10 | 511.2 | 1665.513 |
| rle | 7246 | 3443 | +59 | 518.6 | 1700.471 |
| subsequence | 7147 | 3453 | +69 | 855.1 | 1631.798 |
| share | 7322 | 3403 | +19 | 661.5 | 1553.13 |
| host | 7184 | 3339 | -45 | 494.5 | 1671.802 |
| stack | 6925 | 3400 | +16 | 482.2 | 1754.457 |
| math | 7273 | 3391 | +7 | 498.3 | 1580.922 |
| direct | 10209 | 3450 | +66 | 640.1 | 1529.141 |
| direct-stack | 9635 | 3461 | +77 | 636.5 | 1490.414 |
| direct-registers | 9937 | 3449 | +65 | 673.8 | 1429.742 |
| direct-all | 9363 | 3439 | +55 | 620.7 | 1444.084 |
| host+player | 7142 | 3320 | -64 | 475.4 | 1466.568 |
| player+literal-use | 7249 | 3373 | -11 | 487.3 | 1430.758 |
| tables+host | 7184 | 3335 | -49 | 476.5 | 1469.067 |
| host+dispatch | 7183 | 3329 | -55 | 486.2 | 1502.681 |
| player+node-length | 7237 | 3374 | -10 | 479.3 | 1488.328 |
| tables+player | 7249 | 3368 | -16 | 1302.5 | 3208.521 |
| host+literal-value | 7184 | 3335 | -49 | 13914.8 | 3586.555 |
| player+nodes | 7249 | 3384 | +0 | 1062.3 | 3697.727 |
| tables+dispatch | 7290 | 3382 | -2 | 1008.4 | 3620.495 |
| host+player+active-reg | 7142 | 3319 | -65 | 1391.3 | 3548.213 |
| host+dispatch+player | 7141 | 3317 | -67 | 1935.5 | 7360.358 |
| tables+host+player | 7142 | 3317 | -67 | 1114.2 | 3575.28 |

## vocal

Indata bda3720469823dacc6016b5c510a9b8fb318f7216e261a117d7812f8fb812565. Budget för kombinationer 8. Vinnare host+player.

| Variant | COFF-data och kod | EXE | Skillnad | Bygge | Rendering |
|---|---:|---:|---:|---:|---:|
| original | 26783 | 12952 | +0 | 20533.5 | 1100.938 |
| literal-value | 26831 | 12920 | -32 | 13216.6 | 2458.364 |
| literal-use | 26783 | 12949 | -3 | 18763.2 | 1452.295 |
| tables | 26783 | 12953 | +1 | 15563.6 | 1347.432 |
| nodes | 26783 | 12964 | +12 | 1563.9 | 578.593 |
| node-length | 26780 | 12954 | +2 | 1703.0 | 580.842 |
| helper | 26783 | 12952 | +0 | 1409.3 | 590.17 |
| dispatch | 26782 | 12953 | +1 | 1392.3 | 584.023 |
| active-reg | 26783 | 12952 | +0 | 1408.1 | 582.412 |
| player | 26704 | 12905 | -47 | 1568.7 | 580.6 |
| interval | 26812 | 14652 | +1700 | 1318.6 | 593.191 |
| velocity | 26810 | 13702 | +750 | 1710.4 | 617.438 |
| split | 26788 | 13231 | +279 | 1387.3 | 573.342 |
| rle | 25542 | 13412 | +460 | 1318.5 | 591.43 |
| subsequence | 29135 | 13494 | +542 | 1552.1 | 589.741 |
| share | 26751 | 12971 | +19 | 1375.8 | 605.824 |
| host | 26674 | 12896 | -56 | 1390.8 | 600.534 |
| stack | 26429 | 12960 | +8 | 1356.1 | 575.696 |
| math | 26780 | 12959 | +7 | 1302.7 | 601.46 |
| host+player | 26595 | 12844 | -108 | 1264.3 | 586.647 |
| player+literal-use | 26704 | 12905 | -47 | 1235.4 | 569.261 |
| literal-value+host | 26722 | 12864 | -88 | 1481.3 | 577.188 |
| literal-use+host | 26674 | 12896 | -56 | 1354.4 | 569.447 |
| host+tables | 26674 | 12896 | -56 | 1362.0 | 580.984 |
| player+node-length | 26701 | 12905 | -47 | 1312.8 | 591.356 |
| literal-value+player | 26752 | 12875 | -77 | 1417.6 | 608.467 |
| literal-use+tables | 26783 | 12947 | -5 | 1459.8 | 570.728 |

## Separat kontroll med Rust-exportören

Samma FAST-inställningar och fullständig bitjämförelse. Ny export av song.json gav exakt samma PCM som den lokala song.asm och gjorde även sequencerns specialisering tillgänglig. Alla tre extra varianter nedan gav identiskt ljud mot sin referens. Äldre song.asm med Rust-genererad direktkod, register, sorterade konstanter och kort värd gav 1977 byte vid direktlänkning och 2116 byte med separat värdobjekt i den äldre byggkedjan. Den senare storleken hör till en annan länkningsmetod.

| Variant | COFF-data och kod | EXE | Skillnad | Bygge | Rendering |
|---|---:|---:|---:|---:|---:|
| Ny song |3391|2098|0|595,0|1420,084|
| direct-player-host |4240|1972|-126|1174,4|1500,396|
| direct-player-literal-value-host |4240|1966|-132|792,0|1473,002|
| Vokalutdrag |26783|12952|0|5127,3|1100,807|
| Vokalutdrag med direktkod |29252|13025|+73|4128,7|1246,543|

Glass-Harbor har 21 numrerade nodrutiner medan vokalutdraget återanvänder fyra på 30 nodanrop i patcharna. Att expandera anrop till direktkod kostade packade byte i båda fallen. Tidsvärdena gäller enstaka körningar under varierande belastning.
