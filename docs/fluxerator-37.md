# Fluxerator i fas 37

Lokal import via tools/import_4klang.py av 4klang.inc från Fluxerator. Låtfiler distribueras inte. JSON SHA256 E12989F2D5CD822E49121C35161DD9BF4041C7FB334A44F1B7A496B9A46DDC1F. 44 100 Hz, 5 968 421 stereosample, 14 spår.

Kör releasebyggets `--export-variants Fluxerator.json UT --dsp` och bygg native.asm och dsp-kernels.asm med tools/build-song.ps1 och Crinkler 3.0b INSTANT, HASHTRIES 1, HASHSIZE 4, NASM 3.02. Tiden gäller en körning med export av DSP-varianterna, ASM-hashkontroll och två byggen. Den omfattar varken variantsökning eller PCM-rendering. Mätvärdena gäller dessa fasta varianter. Korta tidsskillnader kan vara mätbrus.

Referens 8e1f90f gav 7 076 respektive 6 701 byte. Båda EXE jämförs med SHA256. Om EXE ändras jämförs ljudet med referensens rendering via tools/render-pcm.ps1. Från 37.2 byggs även direktomvandling och tabell separat utanför tidmätningen. Dubbelrendering i 37.2 tog 180,23 s respektive 169,48 s för DSP kernels. Båda matchade referensens PCM SHA256 4331D15AD3369E12960AC2E45977BB9FACE3F1CEDB6CF0366C54A4F773CC0CD1. Tiderna är enstaka körningar och inkluderar start och filskrivning.

| Steg | Native B | DSP kernels B | Tid s | Jämförelse mot referensen |
|---|---:|---:|---:|---|
| 37.1 | 7 076 | 6 701 | 0,70 | Alla 19 ASM och båda EXE identiska |
| 37.2 | 7 076 | 6 701 | 1,19 | Båda ursprungliga EXE identiska. Direkt 7 049 / 6 675 B, tabell 7 072 / 6 684 B |
| 37.3 | 7 076 | 6 701 | 0,71 | Direkt 6 675 B oförändrad. Omedelbara konstanter 7 730 / 7 777 / 7 753 B i original, fallande och stigande ordning |
| 37.4 | 7 076 | 6 701 | 0,68 | Standardvärden för in. Direkt 6 675 B oförändrad |
| 37.5 | 7 076 | 6 701 | 0,67 | Direkt 6 675 B oförändrad. Import från v2 och v3 ger identisk native ASM |
| 37.6 | 7 076 | 6 701 | 0,74 | Direkt 6 675 B oförändrad. Logiskt stackdjup 5, ingen extra uttryckslagring |
