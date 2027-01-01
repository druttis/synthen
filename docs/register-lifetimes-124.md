# Längre registerlivslängder i skriptad DSP

Fluxerator-shared går från **3 126 till 3 120 byte**. Av 71 sparade
maskinkodsbyte kommer 67 från DSP och fyra från att NASM kan använda
ett kort `jnz CODE_4K_OUT_skip`. Det återstår 620 byte till 2 500.
[4klang-referensen från §123](crinkler-123.md) är 2 463 byte.

## Vad exportern gör

I den strukturerade Extended-koden körs fyra steg efter delning av
skrivningar i optimerbara `CODE_`-block. De använder instruktioner och
operander oberoende av nodnamn.

1. **Heltal**. Behåll värdet i EAX över en villkorlig nollställning,
   addition eller subtraktion. Skriv en gång där vägarna möts. Det
   kräver samma måladress, en separat jämförelseplats och en enda
   hoppkant till sammanflödet. Samma operationer sätter flaggorna.
2. **Laddning**. Använd vänsterledet direkt från minnet efter ett
   rent högerled. Följ stackdjupet och använd vid behov `fsubr` eller
   `fdivr` för rätt operandordning.
3. **ST0**. Ta bort onödiga byten med ST1. Behåll även ett nyss
   skrivet resultat i ST0 när nästa uttryck kan använda det direkt.
   `fst` skriver fortfarande Float32 till minnet. Beräkningen kan
   fortsätta i utökad precision enligt §94.
4. **Array**. Återanvänd både index i EAX och det skrivna värdet i
   ST0 när två uttryck förenas med addition eller multiplikation.
   Indexet kommer från skalärminnet som ligger skilt från arrayen.
   Mellan skrivning och återläsning tillåts endast en känd följd av
   flyttalsoperationer utan skrivningar. Båda uttrycken ryms i två
   register ovanför inkommande signaler även i den nya ordningen.

## Samma layout och länkning för alla försök

Varje rad använder den tidigare vinnarens layout. Kodsiffrorna är
råbyte i NASM-objektet utan värd. DLL och ENV ingår i DSP som ingår
i `.text`. EXE är hela den packade spelaren med värd.

| Aktiva steg | .text | DSP | DLL | ENV | EXE |
|---|---:|---:|---:|---:|---:|
| Bas §123 | 2 147 | 1 559 | 333 | 298 | 3 126 |
| Heltal | 2 135 | 1 547 | 321 | 298 | 3 128 |
| Laddning | 2 115 | 1 531 | 323 | 296 | 3 133 |
| ST0 | 2 134 | 1 546 | 326 | 298 | 3 131 |
| Laddning + ST0 | 2 099 | 1 515 | 316 | 296 | 3 126 |
| Laddning + ST0 + array | 2 088 | 1 504 | 305 | 296 | 3 131 |
| Heltal + laddning + ST0 | 2 087 | 1 503 | 304 | 296 | 3 133 |
| Heltal + laddning + array | 2 092 | 1 508 | 300 | 296 | 3 124 |
| **Alla fyra** | **2 076** | **1 492** | **293** | **296** | **3 120** |

Initierade data är 3 554 byte i varje rad, varav 286 opkoder och
1 051 operandbyte. BSS är 14 338 596 byte. Antalet disassemblerade
DSP-instruktioner faller från 590 till 563 och antalet med minnesoperand
från 314 till 304. Det är statiska antal. En separat variant med
villkorlig kopiering via EAX i ENV sparade tre råbyte men gav 3 133
byte ensam. Den togs bort.

Crinklers uppskattade bidrag för DSP går från 820,22 till 815,37
byte. DLL går från 206,66 till 201,31 och ENV från 121,78 till 123,26.
Det är kombinationens faktiska filstorlek som avgör.

## Verifiering

Kör med användarens lokala låt och Crinkler 3.0b i PowerShell.

```powershell
cargo run --locked --release --bin synthen -- --pack-exe Fluxerator/Fluxerator-shared.json target/result.exe --crinkler "$env:SYNTHEN_TEST_CRINKLER" --size-budget 24 --optimize-calls --outline
```

För delmätningarna användes samma strukturerade program före
`lower_math` för `vm-cursor-mono-dec-inline-ret`. Kör endast angivna
steg i `src/export/asm/math.rs` i ordningen ovan, skriv med
`render_data_sections` och använd samma länkning som i §123.
Alla nio ASM-varianterna kontrollerades mot en separat körning direkt
från detta program. Provväxlarna ingår inte i exportern.

NASM 3.02 med `-Werror -f win32`, `tools/play.asm`, Windows SDK
10.0.26100.0 och `/COMPMODE:FAST /HASHTRIES:1 /HASHSIZE:64 /ORDERTRIES:1000`.
Basens EXE matchade §123 byte för byte. Den ordinarie sökningen gav
174 byggen utan byggfel. Referensen och vinnaren
`vm-cursor-mono-dec-inline-ret+data+data-FAST-64-1000` helrenderades
enligt §94. Rapportbygget och vinnaren gav identiska filer med SHA-256
`7DB891445BFD38BC589CAA85BE9C4F61350010B1E1EEB575C4A4F12F6F10C4BE`.

Syntetiska ASM-prov täcker bland annat alias, alternativa ingångar,
delregister och sex inkommande signaler. Win32-provet i
`tests/variable_loops.rs` verifierar två instanser med olika omslag
och bestående arraydata i både Extended och Float32.
