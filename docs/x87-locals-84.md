# Kortlivade DSP-värden på x87-stacken

Fas 84 jämför Snabb ASM på 073ee39 med samma export efter ändringen. Underlaget är den lokala Fluxerator-shared.json med 11 delade skriptrutiner vid 44 100 Hz.

I tabellfri Float32-export räknar kompilatorn alla åtkomster per patch före fysisk minnesplacering. En privat skrivning följd av en eller två direktläsningar kan ersättas med ett kvarliggande värde och vid behov en kopia. En oberoende laddning före läsningen kräver ett byte av operandordning med fxch. Alla anrop måste medge samma ändring. Extended behåller minnesvägen eftersom skrivningen i sig kan behövas för avrundning. Fasta VM-rutiner är oförändrade.

| Mått i byte | Före | Efter | Skillnad |
|---|---:|---:|---:|
| .text | 3 583 | 3 577 | −6 |
| .data | 3 977 | 3 977 | 0 |
| .bss | 5 980 532 | 5 980 332 | −200 |
| EXE INSTANT | 4 106 | 4 111 | +5 |
| EXE SLOW | 3 821 | 3 827 | +6 |

Sektionerna kommer från NASM med `-Werror -f win32` utan uppspelningskod. BSS är reserverat minne. För båda EXE-filerna användes samma tools/play.asm, Windows SDK x86, Crinkler 3.0b och HASHTRIES 1. INSTANT använde HASHSIZE 4 och SLOW använde HASHSIZE 64 med ORDERTRIES 0. Ingen full sökning över packningsvarianter gjordes.

Antalet statiska fld/fstp dword via edx sjönk från 136 till 132. Motsvarande antal via [ebx] ökade från 133 till 135 för att bevara avrundning. Det säger inget om exekveringstid. Den mindre koden gav större packade filer i båda försöken.

Win32-rendering med tests/support/render.asm och SINGLE_RENDER gav identiska 47 747 368 byte för alla 5 968 421 stereosampel före och efter. Jämförelsen gäller Synthen mot föregående Synthen. Den mäter inte ljudlikhet med 4klang.
