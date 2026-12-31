# Kompakt Win32-export

Fluxerator-shared, NASM 3.02, Crinkler 3.0b, `--outline --optimize-calls --size-budget 24`. Storlekar i byte.

## 96. EBX-bas för globaler och konstanter

Spelaren kopierar vid behov literaler till BSS före vm_tmp efter nollställning. Skript kan då nå både literaler och närliggande globala värden via EBX. Direkt export minskade från 2971 till 2888 kodbyte och från 3824 till 3816 databyte. EBX ensam gav 3636 efter sökning. Med båda alternativen vann absoluta adresser på 3626 som i fas 95, 112 byggen och två renderingar. 350 bibliotekstester och fem riktade tester godkända, inklusive upprepad rendering med RNG.

## 97. Heltalsoperationer och booleska uttryck

INC/DEC kräver känt utgångsvärde och döda flaggor. Intilliggande nollskrivningar delar FLDZ. Gate och trigger kombineras direkt i CL vid nästlad logik. Direkt kod 2845 byte. Crinkler 3618 byte med separata laddningar, 112 byggen och två renderingar. 353 bibliotekstester och åtta riktade godkända.

## 98. Kanoniska instruktioner och register

Konstanter placeras sist vid kommutativa operationer över rena deluttryck. EAX frigör ECX för parameterbasen där slotindex kan flyttas säkert. Direkt kod 2835 byte. Crinkler 3618 byte med separata laddningar, 112 byggen och två renderingar. 356 bibliotekstester och elva riktade godkända.
