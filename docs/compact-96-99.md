# Kompakt Win32-export

Fluxerator-shared, NASM 3.02, Crinkler 3.0b, `--outline --optimize-calls --size-budget 24`. Storlekar i byte.

## 96. EBX-bas för globaler och konstanter

Spelaren kopierar vid behov literaler till BSS före vm_tmp efter nollställning. Skript kan då nå både literaler och närliggande globala värden via EBX. Direkt export minskade från 2971 till 2888 kodbyte och från 3824 till 3816 databyte. EBX ensam gav 3636 efter sökning. Med båda alternativen vann absoluta adresser på 3626 som i fas 95, 112 byggen och två renderingar. 350 bibliotekstester och fem riktade tester godkända, inklusive upprepad rendering med RNG.

## 97. Heltalsoperationer och booleska uttryck

INC/DEC kräver känt utgångsvärde och döda flaggor. Intilliggande nollskrivningar delar FLDZ. Gate och trigger kombineras direkt i CL vid nästlad logik. Direkt kod 2845 byte. Crinkler 3618 byte med separata laddningar, 112 byggen och två renderingar. 353 bibliotekstester och åtta riktade godkända.

## 98. Kanoniska instruktioner och register

Konstanter placeras sist vid kommutativa operationer över rena deluttryck. EAX frigör ECX för parameterbasen där slotindex kan flyttas säkert. Direkt kod 2835 byte. Crinkler 3618 byte med separata laddningar, 112 byggen och två renderingar. 356 bibliotekstester och elva riktade godkända.

## 99. Gemensam nodprolog och registerskydd

Sju lokala basberäkningar ersattes av en gemensam efter opkodhämtningen. Detta kostar tre instruktioner även vid VMOP. Fyra rutiner behöver fortfarande skydda EBP. Packaren genererar en separat layout för gemensam prolog så att kortare hopp inte slår ut de lokala alternativen vid fysisk kontroll. Direkt kod 2738 byte och data 3816 byte. INSTANT 3996, SLOW 3733. Gemensam prolog med absoluta adresser och FAST 64 1000 vann på 3602 byte efter 136 byggen, två helrenderingar och noll byggfel. Lokal vinnare från fas 98 gav fortfarande 3618. Release 883 godkända, 122 ignorerade. Separata körningar för stack och avrundning 20/20, ASM och matematik 19/19, export 3/3. Ingen jämförelse av ljudlikhet.
