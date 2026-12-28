# Inbyggd packning i Synthen

Storlekslägena provar även Extended, x87 med 24 bitars mantissa, selektiv avrundning och Float32 för temporära värden när det är möjligt. Alla jämförs med samma strikta Float32-referens. Det äldre jämförelseskriptet `tools/pack-song.ps1` använder enbart Float32.

## En gemensam ljudkontroll efter packningen

F6 och Rust-kommandona `--pack-asm` och `--pack-exe` använder packad storlek för att välja vilka kombinationer som ska byggas. Först när alla valda byggen är klara renderas referensen. Därefter provas mindre kandidater från minst till störst tills hela PCM-strömmen matchar. Lika stora kandidater provas i byggordning. Ett byte av enbart uppspelare återanvänder ljudkontrollen. Diagnosläget `--verify-all` renderar varje unikt bygge efter packningen.

Inlining kombinerar förbättringar stegvis. Om tre eller fler enskilda försök sparar byte provas även en väg som hoppar över den minsta varianten. Det ger alternativ om den minsta visar sig felaktig. En begränsad extrabudget kan gå till en variant som senare underkänns. Då fortsätter ljudkontrollen i den färdiga listan utan att starta om packningen.

Körning på `demos/songs/song.json` med f32, Crinkler 3.0b INSTANT och 12 extraförsök. Alla tre jobben gav identiska ASM- och EXE-filer. Den breda sökningen hade 45 kandidater mindre än referensens 2 209 byte. Första ljudkontrollen startade efter bygge 560.

| Val | Byggen | Rendering av referens och kandidater | EXE i byte |
|---|---:|---:|---:|
| Standard | 21 | 2 | 2 101 |
| `--verify-all` | 21 | 21 | 2 101 |
| `--optimize-calls --outline` | 560 | 2 | 2 101 |

## Tidigare mätning med ljudkontroll av mellanvinnare, 27 december 2026

Windows x64, NASM 3.02, Crinkler 3.0b med `/COMPMODE:INSTANT /HASHTRIES:1 /HASHSIZE:4`, Windows SDK 10.0.26100.0 för x86. Projektens ordinarie precision, oförändrat slumpfrö och 12 extraförsök. Inlining och outlining var avstängda i jämförelsen. Varje tid är en enskild körning i sekunder med varierande belastning på datorn. Total tid inkluderar projektinläsning, röstanalys och sparande.

| Låt | Sökning | EXE i byte | Byggen | Rendering inklusive referens | Byggtid | Ljudkontroll | Totalt |
|---|---|---:|---:|---:|---:|---:|---:|
| song | Rust, minsta först | 2101 | 21 | 2 | 2,15 | 1,69 | 7,97 |
| song | Rust, verifiera alla | 2101 | 21 | 21 | 2,14 | 17,80 | 24,04 |
| song | PowerShell | 2101 | 30 | 30 | – | – | 51,96 |
| Glass-Harbor | Rust, minsta först | 3568 | 30 | 3 | 4,93 | 5,97 | 23,44 |
| Glass-Harbor | Rust, verifiera alla | 3568 | 30 | 30 | 3,86 | 48,87 | 63,71 |
| Glass-Harbor | PowerShell | 3572 | 36 | 36 | – | – | 138,57 |

För skriptet räknas ett anrop av PCM-verktyget som en rendering. Dess testspelare kör internt två gånger för att kontrollera repeterbarhet. Rust använder en rendering per ljudprov. Skriptet mäter även dubbletter. Därför isolerar jämförelsen mellan de två Rust-lägena bäst effekten av att skjuta upp ljudkontrollen.

Båda Rust-lägena provade samma lista i samma ordning för respektive låt. Vinnande ASM och EXE var byteidentiska mellan lägena. Alla varianter i den fullständiga ljudkontrollen matchade referensen. En oberoende rendering med det äldre Win32-testverktyget gav identisk stereo-PCM för skriptets och Rusts vinnare i hela song (737 280 ramar) och Glass-Harbor (1 404 878 ramar). Återbygge med `tools/build-song.ps1` gav identiska EXE-filer.

På Glass-Harbor vann compact bland grundvarianterna. Rust provade även ändringar av den specialiserade referensen och hittade en fyra byte mindre spelare. Den tredje ljudkontrollen behövdes för att verifiera mellanvinnaren.

## Inlining och ursprunglig struktur

Med `--optimize-calls --outline --size-budget 100` på song.json gav Rust 496 unika byggen och 99 renderingar inklusive referens och mellanvinnare. 397 byggen behövde aldrig renderas. 46 unika extraförsök var tillämpliga. Sökningen gav samma ASM och EXE på 2101 byte som den kortare körningen. Vinnaren kombinerade direktkod, registeråteranvändning, specialiserad sequencer, sorterade konstanter och kort WinMM-värd.

Tidigare skriptkörning med samma flaggor gav 2124 byte efter 463 byggen. Förbehandling av den inlinade vinnaren lämnade endast fyra tillämpliga extraförsök. Det tidigare separata provet på ursprunglig struktur gav 2101 byte. Den inbyggda sökningen behåller båda vägarna. Inlining provar enskilda rutiner och kombinerar förbättringar stegvis. Den provar inte alla tänkbara kombinationer.

## Upprepa jämförelsen

Bygg med `cargo build --release --locked` och ange sökvägen till Crinkler i `$cr`. Kör från projektroten. Använd olika mål för varje prov.

```powershell
$app = './target/release/synthen.exe'
foreach ($name in 'song','Glass-Harbor') {
    $song = "$env:SYNTHEN_DEMO_DIR/songs/$name.json"
    & $app --pack-exe $song "target/$name-native.exe" --size-budget 12 --crinkler $cr
    & $app --pack-exe $song "target/$name-all.exe" --size-budget 12 --crinkler $cr --verify-all
    ./tools/pack-song.ps1 -Song $song -Output "target/$name-script.exe" -SizeBudget 12 -Crinkler $cr
}
```

Sätt `SYNTHEN_TEST_CRINKLER` till sökvägen till Crinkler.exe för de verktygsberoende testerna. Kör `cargo test --locked --release -- --include-ignored` på Windows med NASM och Windows SDK installerade. Se [exportguiden](../README.md#export) för användning i editorn.
