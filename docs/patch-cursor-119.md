# Privat skriptminne i den löpande parameterspegeln

## Kostnaden för FST

Samma lokala Fluxerator-shared.json och verktyg som i
[§118](implicit-addresses-118.md). Varje FST-anrop hade en opkod,
lägesflaggor, tre slotadresser och ett reglage. Av 31 anrop var 11
direkta, 9 använde återkopplingsläget och 11 behövde föregående sample.
Alla anrop delar en skriptrutin och samma postbredd. Därför kostade
adressen till privat historik 31 byte trots bara 11 aktiva användare.

| Mätning i byte | §118 | §119 |
|---|---:|---:|
| FST-adresser | 93 | 62 |
| Explicita skriptadresser totalt | 283 | 252 |
| Patchström | 1393 | 1362 |
| Maskinkod i låtobjektet | 2282 | 2274 |
| Initierade data i låtobjektet | 3610 | 3579 |
| BSS i låtobjektet | 14338820 | 14338696 |
| Hela spelaren med Crinkler FAST | 3208 | 3197 |

## Så fungerar det

Spelaren har redan en separat 32-bitars spegel av varje råbyte i
patchströmmen. ESI följer posten och den delade prologen beräknar
`normalized + (esi - patches_data) * 4`. I FST sparas pekaren i EBP.
En lägesflagga läses alltid ur rådata. Dess spegelord är ledigt.

Kompilatorn väljer en flaggbyte med samma värde för alla anrop som
behöver den privata variabeln. Den gör XOR med detta värde i alla
poster och inverterar motsvarande bitvillkor i koden. I mätningen
blir 1, 2 och 4 i stället 5, 6 och 0. De användare som behöver minnet
får därför +0.0 i spegeln vid varje ny rendering. Under uppspelning
ändras endast spegelordet. Ingen extra räknare eller initieringsloop
behövs.

Utdrag ur den nya rutinen efter omordning av fälten.

```nasm
.at21:
    fld dword [ebp+0]
    movzx ecx, byte [esi+2]
    fstp dword [edi+ecx*4]
.at23:
    test byte [esi+0], 4
    jnz .at29
    movzx ecx, byte [esi+1]
    fld dword [edi+ecx*4]
    fld dword [ebp+12]
    fadd st0, st0
    fmulp st1, st0
    fstp dword [ebp+0]
.at29:
    add esi, 4
```

## När varianten får användas

* Endast den kompakta Extended-spelaren och sammanhållen patchström.
  Skilda spår och master måste ha unika strömmar även efter koddelning.
* Högst ett privat floatord per anrop. Bevisa ett läs- och skrivpar,
  startvärde med nollbitar och frånvaro av andra användare. Kontrollera
  även routing, räknare, aktivitet och Global. Hoppar ett anrop över båda
  åtkomsterna behöver dess flagga inte ge noll.
* Använd bara riktiga bitfält och avstå vid delning med stackstyrning.
  Båda åtkomsterna måste finnas kvar efter kodgenerering, med samma
  position och utan överlappande normaliserad parameter. Vid
  `$gate || history` och motsvarande triggeruttryck måste båda operanderna
  finnas på stacken. Direktkombinationen för vanlig slotläsning utgår.
* Den nya varianten deltar i ordinarie INSTANT-sökning. Tidigare
  kandidater finns kvar. Samma tak om 48 extra länkningsförsök gäller.
  Ingen ändring av VM-block, snabbexport, språk eller JIT.

## Storleksprov

Följande separata ASM-försök jämfördes med samma FAST-flaggor.
De var storleksprov. Slutlig genererad variant kontrollerades separat.

| Försök | EXE i byte |
|---|---:|
| Lägesbitar i lediga adressvärden | 3221 |
| Egen löpande pekare och separat historik per sektion | 3216 |
| Separat bank med samma förskjutning som spegeln | 3200 |
| Separat bank med destinationsslot som index | 3199 |
| Ledigt spegelord och inverterad bit med XOR vid export | 3197 |

Crinklers rapport uppskattar patchströmmen till 773,5 byte mot 785,3
tidigare. FST-koden står för cirka 70 byte. Besparingen i spegelns BSS
är fyra byte per borttagen operand. De gamla privata slotarna kan ligga
kvar oanvända för att bevara övriga relativa adresser.

## Verifiering

Vinnaren `vm-cursor-mono-dec-inline-ret+data-FAST-64-1000` använder
HASHTRIES 1. Av 182 byggen var 134 grundbyggen och 48 extra länkar.
Inga byggfel. Referens och vinnare helrenderades enligt §94. Övriga
180 ljudtestades inte. Återbygge med /REPORT gav byteidentisk EXE.
Mätbygget använde opt-level 0 för Rust-paketet. Ordinarie release gav
identisk snabbexport av låten och startpatchen.

Separata länkprov på samma spelarkod med HASHTRIES 25, HASHSIZE 64
och ORDERTRIES 2000 gav FAST 3195, SLOW 3188 och VERYSLOW 3186 byte.
De ligger utanför standardsökningen och har inte helrenderats separat.
Ingen spelare startades för uppspelning.
