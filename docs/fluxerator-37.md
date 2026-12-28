# Fluxerator i fas 37

Lokal import via tools/import_4klang.py av 4klang.inc från Fluxerator. Låtfiler distribueras inte. JSON SHA256 E12989F2D5CD822E49121C35161DD9BF4041C7FB334A44F1B7A496B9A46DDC1F. 44 100 Hz, 5 968 421 stereosample, 14 spår.

Kör releasebyggets `--export-variants Fluxerator.json UT --dsp` och bygg native.asm och dsp-kernels.asm med tools/build-song.ps1 och Crinkler 3.0b INSTANT, HASHTRIES 1, HASHSIZE 4, NASM 3.02. Tiden gäller en körning med export av DSP-varianterna, ASM-hashkontroll och två byggen. Den omfattar varken variantsökning eller PCM-rendering. Mätvärdena gäller dessa fasta varianter. Korta tidsskillnader kan vara mätbrus.

Referens 8e1f90f gav 7 076 respektive 6 701 byte. Båda EXE jämförs med SHA256. Om ASM ändras jämförs ljudet med referensens rendering via tools/render-pcm.ps1.

| Steg | Native B | DSP kernels B | Tid s | Jämförelse mot referensen |
|---|---:|---:|---:|---|
| 37.1 | 7 076 | 6 701 | 0,70 | Alla 19 ASM och båda EXE identiska |
