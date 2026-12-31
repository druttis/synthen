# Fast avrundningsläge och inlining i x87-exporten

Extended laddar 0x077f efter FNSAVE och återställer värden med FRSTOR. Round down gäller också vid lagring av float. Explicit round, afract och heltalsfas använder tillfälligt närmaste jämna heltal. Heltalsdivision och int använder trunkering. Varken JIT eller intern Float32-referens byter standardläge.

Den tabellfria exporten skriver FSIN för radianer och FRNDINT för floor. Den använder inte längre manuell argumentreduktion för sinus vid |x| ≥ 2⁶³ eller specialfall för oändliga exp2-argument. Dessa indata kan ge andra resultat. Exp2 beräknas fortfarande med F2XM1 och FSCALE. FADD från minnet sparar en stackplats jämfört med FLD1 följt av FADDP. Vid åtta levande värden används befintlig temporärlagring i 80 bitar för fract och exp2.

Snabbexporten inlinar fract vid högst sju vanliga anropsställen och exp2 vid ett. Vid packning jämförs även de andra kombinationerna för sammanhängande ström med inlagda nodkroppar och gemensam prolog. Alla kör med samma avrundningsläge. Ingen ny koddelning mellan noder har införts.

## Fluxerator-shared

Mätt med NASM 3.02, Crinkler 3.0b och samma sökval som i [fas 99](compact-96-99.md). Direkt export gav 2688 byte kod och 3816 byte data. INSTANT gav 3958 och SLOW 3696 byte. Packningssökningen med --outline --optimize-calls --size-budget 24 gav 3571 byte jämfört med 3602 byte i fas 99. Av 148 lyckade byggen helrenderades referensen och vinnaren enligt §94. Vinnaren använder absoluta adresser, inlinad fract och exp2, data-layout och FAST 64 1000. NASM:s förbehandlade kod innehöll två FSIN, fyra F2XM1 och sju FRNDINT. Ett explicit round i delayrutinen växlar till närmaste jämna heltal och tillbaka.
