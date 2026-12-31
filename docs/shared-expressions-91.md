# Delade DSP-uttryck i ENV

Mätning på Fluxerator-shared vid 44 100 Hz med e021267. Båda snabbexporterna återskapades och jämfördes byte för byte med underlaget från [fas 90](normalized-base-90.md). Försöken gjordes på separata kopior av färdig ASM. Inget nytt optimeringspass ingår i exportern.

## Försök

Attack och decay läser olika parametrar och modulering. I Strict lämnar båda summan och multiplikatorn på x87-stacken. Ersätt de två identiska avslutningarna med var sitt anrop till en lokal rutin efter ENV:s ovillkorliga avslut och före dess skip-etikett. Rutinen hoppar vidare till samma exp2 så att dess ret går direkt till anroparen.

```asm
.rate:
    fstp dword [ebx]
    fmul dword [ebx]
    fstp dword [ebx]
    fld dword [ebx]
    jmp vm_exp2
```

Två gånger 13 byte blir 10 + 13 byte. I Compact återstår bara fmulp och call. Där skulle 14 byte bli 17, så den varianten valdes bort före länkning. Release läser ett färdigberäknat värde och saknar motsvarande anrop.

Release och decay beräknar båda max med olika undre gränser på stacken. Flytta de två identiska jämförelseblocken från första fucomi till och med fstp st1 till en gemensam lokal rutin med ret. Behåll de lokala hoppen för oordnade värden. I Strict ingår också föregående fstp och fld via [ebx]. Ersätt vardera blocket med ett anrop. I kombinationsprovet ligger maxrutinen efter rate.

## Resultat i byte

| Läge och försök | .text | INSTANT | SLOW | SLOW mot referens |
|---|---:|---:|---:|---:|
| Strict referens | 3 272 | 4 103 | 3 823 | 0 |
| Strict rate | 3 269 | 4 108 | 3 833 | +10 |
| Strict max | 3 265 | 4 113 | 3 837 | +14 |
| Strict båda | 3 262 | 4 117 | 3 845 | +22 |
| Compact referens | 3 059 | 4 087 | 3 807 | 0 |
| Compact max | 3 056 | 4 098 | 3 816 | +9 |

.data var 3 884 byte och .bss 5 979 960 byte i samtliga fall. Parameterströmmen ändrades inte. [Samma NASM- och Crinkler-metod som i fas 88](x87-memory-88.md) med två fasta länkningar per variant. Ingen full sökning. Alla fyra Win32-varianterna gav bitidentisk PCM mot respektive referens över 5 968 421 stereosampel.

Behåll befintlig kod. Med två anropsställen blev varje packad fil större i båda mätningarna. Resultatet säger inget säkert om längre uttryck eller fler anropsställen.
