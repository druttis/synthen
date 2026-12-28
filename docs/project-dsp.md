# Project DSP

Välj fliken **DSP**. Ett påbörjat utkast finns kvar om du byter flik i samma låt. Fliken **Standard Library** visar de inbyggda funktionerna. Kopiera en funktion till **Project Code** för att ändra den i hela låten. Klicka på **Apply** för att kontrollera alla patchar och börja använda koden. **Esc** avbryter utkastet. Spara sedan låten. Fristående nod- och patchfiler behöver samma projektdefinitioner när de importeras i en annan låt.

## Ersätt en funktion

Det här exemplet gör om alla anrop av `random()` till en växlande sekvens. Prova det på en oscillator med slumpad startfas. Ta bort definitionen för att återställa standardgeneratorn.

```c
global float polarity = 1.0;
fn random() {
    polarity = -polarity;
    return polarity * 0.25;
}
```

En lokal funktion i noden har högst prioritet. Sedan kommer projektets funktion och sist bibliotekets. Bibliotekets sex funktioner är `random()`, `sin(x)`, `fract(x)`, `floor(x)`, `abs(x)` och `exp2(x)`. Använd prefixet `builtin_` för att komma åt originaloperationen även inifrån en ersättning. Till exempel ger `fn sin(x) { return builtin_sin(x) * 0.5; }` halva amplituden. Anrop av `phasesin` påverkas inte av att du byter ut `sin`.

## Dela data

Skriv detta i Project Code.

```c
const float mix = 0.5;
global float samples[2];
global int draws = 0;
fn smooth(x) {
    draws += 1;
    samples[1] = samples[0];
    samples[0] = x;
    return mix * (samples[0] + samples[1]);
}
```

Använd sedan funktionen i en vanlig nod.

```c
audioout l,r;
l = smooth(random());
r = l;
```

Alla anrop i spelaren delar samma två senaste värden. Pre kör först, därefter instrumentens röster och till sist Post med effekter och master. En senare läsning ser den senaste skrivningen, även i samma sample. Använd lokala `float`- eller `int`-variabler i en Voice-nod för historik som ska vara separat för varje röst.

* Definiera funktioner före anrop. Parametrar och resultat är float. Argument beräknas en gång från vänster till höger. Rekursion tillåts inte.
* `const` deklarerar en skrivskyddad skalär. `global` ger en variabel eller en nollinitierad array. Båda stöder int och float. Totalt ryms 1024 globala 32-bitarsord per spelare.
* Globala värden överlever nya toner. Ny uppspelning eller byte av projektkod återställer projektminnet. Enskilda noder kan läsa och skriva variabler direkt.

## Summera flera röster

Deklarera exempelvis två signaler i **DSP → Project Code** och välj **Apply**.

```c
accum float reverbSend;
global float held;
```

Koppla en signal till **ACCUMULATE** i instrumentet. Välj `reverbSend` i noddialogen. Använd **READ** med samma namn i en FX-patch. Om två röster bidrar med 0,25 och 0,5 läser effekten 0,75. Vid nästa sample börjar summan på noll. Flera läsningar påverkar inte värdet.

Båda noderna kan också välja `held`. Då ligger summan kvar mellan samples. Egen DSP-kod kan både skriva över ett värde med `held = signal;` och addera med `held += signal;`. Samma operationer fungerar för `reverbSend`. Välj ett eget namn per kanal för stereo. Alla skalära `accum float` delar projektets minnesbudget med `global`.

## Export och mätning

Exempelkoden (i det tidigare demomaterialet) ersätter standardgeneratorn i song.json (i det tidigare demomaterialet) och använder samma kurva tre gånger. Öppna låten och klistra in koden i Project Code. Spara en kopia efter Apply.

F6 ger specialiserad kod. Vid packning med `tools/pack-song.ps1` provas också delrutiner för upprepade raka x87-block när låten har projektkod. Funktionerna expanderas först. Därför kan delningen omfatta en del av en funktion eller flera uttryck. Förgreningar och osäkra block lämnas kvar. Packaren väljer minsta fullständiga EXE efter Crinkler. Med `-OptimizeCalls` provas ytterligare inlining.

### Mätning med exempelkoden

Win32, normal precision och 737 280 stereoramar. Tiderna är medianen av fem renderingar före packning efter två uppvärmningsvarv med `tools/measure-outlining.ps1`. Crinkler-storleken avser hela spelaren. Alla tre varianterna gav samma SHA-256 för stereoljudet.

| Specialized | Anropsställen till delade block | EXE i byte | Tid i ms |
|---|---:|---:|---:|
| Inlinad | 0 | 2 301 | 1 605,61 |
| Exakta block | 24 | 2 367 | 1 618,25 |
| Parametriserade block | 4 | 2 328 | 1 574,49 |

Packaren valde inlinad specialized bland tolv kandidater inklusive bytepooler. Den här serien kördes efter avslutad kompilering. Tiderna varierade tydligt mellan mätserierna, så de små skillnaderna visar ingen säker hastighetsvinst. Den minsta filen kan variera med projektet.
