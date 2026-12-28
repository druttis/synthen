# Fluxerator i fas 37

Lokal import via tools/import_4klang.py av 4klang.inc från Fluxerator. Låtfiler distribueras inte. JSON SHA256 E12989F2D5CD822E49121C35161DD9BF4041C7FB334A44F1B7A496B9A46DDC1F. 44 100 Hz, 5 968 421 stereosample, 14 spår.

Kör releasebyggets `--export-variants Fluxerator.json UT --dsp` och bygg native.asm och dsp-kernels.asm med tools/build-song.ps1 och Crinkler 3.0b INSTANT, HASHTRIES 1, HASHSIZE 4, NASM 3.02. Tiden gäller en körning med export av DSP-varianterna, ASM-hashkontroll och två byggen. Den omfattar varken variantsökning eller PCM-rendering. Mätvärdena gäller dessa fasta varianter. Korta tidsskillnader kan vara mätbrus.

Referens 8e1f90f gav 7 076 respektive 6 701 byte. Båda EXE jämförs med SHA256. Om EXE ändras jämförs ljudet med referensens rendering via tools/render-pcm.ps1. Från 37.2 byggs även direktomvandling och tabell separat utanför tidmätningen. Dubbelrendering i 37.2 tog 180,23 s respektive 169,48 s för DSP kernels. Båda matchade referensens PCM SHA256 4331D15AD3369E12960AC2E45977BB9FACE3F1CEDB6CF0366C54A4F773CC0CD1. Tiderna är enstaka körningar och inkluderar start och filskrivning.

| Steg | Native B | DSP kernels B | Minst verifierad B | Tid s | Jämförelse mot referensen |
|---|---:|---:|---:|---:|---|
| 37.1 | 7 076 | 6 701 | 6 701 | 0,70 | Alla 19 ASM och båda EXE identiska |
| 37.2 | 7 076 | 6 701 | 6 675 | 1,19 | Båda ursprungliga EXE identiska. Direkt 7 049 / 6 675 B, tabell 7 072 / 6 684 B |
| 37.3 | 7 076 | 6 701 | 6 675 | 0,71 | Direkt 6 675 B oförändrad. Omedelbara konstanter 7 730 / 7 777 / 7 753 B i original, fallande och stigande ordning |
| 37.4 | 7 076 | 6 701 | 6 675 | 0,68 | Standardvärden för in. Direkt 6 675 B oförändrad |
| 37.5 | 7 076 | 6 701 | 6 675 | 0,67 | Direkt 6 675 B oförändrad. Import från v2 och v3 ger identisk native ASM |
| 37.6 | 7 076 | 6 701 | 6 675 | 0,74 | Direkt 6 675 B oförändrad. Logiskt stackdjup 5, ingen extra uttryckslagring |
| 37.7 | 7 076 | 6 701 | 6 675 | 0,67 | Direkt 6 675 B oförändrad. Slutlig automatisk sökning bekräftar valet |

## Automatisk packning

Kör `synthen --pack-exe Fluxerator.json song.exe --crinkler SÖKVÄG --size-budget 0` med ett nytt utfilnamn. De ordinarie varianterna ingår även vid budget noll.

| Kod | Byggen | Byggtid | Ljudkontroll | Totalt | Minsta verifierade EXE |
|---|---:|---:|---:|---:|---:|
| Före 37.1 | 73 | 13,96 s | 169,33 s | 183,61 s | 6 701 B |
| Efter 37.2 | 77 | 14,56 s | 184,17 s | 199,05 s | 6 675 B |
| Efter 37.6, verifierad i 37.7 | 80 | 15,25 s | 185,53 s | 201,11 s | 6 675 B |

Vid varje sökning renderades referensen och den minsta kandidaten. De övriga kandidaterna mättes på storlek. Samtidiga kompileringar och tester kan påverka tiderna. Den utökade sökningen med inlining, outlining och budget 100 kördes bara före fasen. §37.8 var redan införd vid referensmätningen.

Direktomvandling av normaliserade operander i `dsp-kernels` sparade 26 byte från 37.2 och framåt. EXE SHA256 3EF6E9CA43AC4E8AE9A8BFC9829B503F5C13A5F0F7541D99D0FD67D17D2BB597. Avståndet till 4 096 byte är 2 579 byte. Jämförelsen gäller Synthen-renderingen av importen. Projektet har inga modin-deklarationer. Dess maximala logiska stackdjup är fem. Sätt `SYNTHEN_BENCH_SONG` till låtens sökväg och kör `cargo test --release --bin synthen measure_song_stack_depth -- --ignored --nocapture` för att mäta djupet.

## Separat prov av djupa uttryck

Sätt `SYNTHEN_TEST_CRINKLER` till Crinkler.exe och kör `cargo test --release --lib measure_expression_spills -- --ignored --nocapture`. Ett spår med nästlade subtraktioner, Float32, 48 kHz, 128 BPM, fyra rader per slag, 64 rader och avstängd rösthantering. Tiderna avser enbart rendering av 360 000 stereosample. Median av tre QPC-mätningar efter uppvärmning. Alla körningar jämfördes bitvis mot förväntat ljud.

| Logiskt djup | Spillplatser | Uttrycksminne i BSS | EXE | Rendering |
|---:|---:|---:|---:|---:|
| 7 | 0 | 0 B | 1 083 B | 9,564 ms |
| 8 | 0 | 0 B | 1 087 B | 9,294 ms |
| 9 | 1 | 10 B | 1 097 B | 10,352 ms |
| 16 | 8 | 80 B | 1 132 B | 16,879 ms |
| 24 | 16 | 160 B | 1 171 B | 26,503 ms |

Varje större djup innebär även fler beräkningar. Minneskolumnen räknar bara den återanvändbara uttryckslagringen. Matematikrutinerna har separat temporärlagring. Vid särskilda JIT-prov med flera läsare, villkor och arrayindex var Cranelifts ramstorlek 144, 160, 176 och 416 byte vid djup 7, 8, 9 och 24 på testmaskinen. Detta inkluderar bland annat sparade register. Rust-spelaren reserverade 152 byte per röst för 19 logiska värden.
