# Tre låtar för Synthen

Välj **Open Song** i trackern och öppna en JSON-fil från `songs`. Mellanslag startar och stoppar. Varje låt innehåller alla sina instrument och effekter. Spara gärna egna versioner med nya namn.

| Låt | Stil | BPM | Lyssna efter |
|---|---|---:|---|
| [Side Street](songs/Side-Street.json) | House | 124 | Korta mollackord mellan slagen. Kicken försvinner i takt 9 medan ackorden fortsätter. |
| [Switchyard](songs/Switchyard.json) | Drum and bass | 172 | Svaga virvelslag mellan accenterna och en bas med rörlig klang. Pukorna markerar vart fjärde taktbyte. |
| [Pale Orbit](songs/Pale-Orbit.json) | Ambient | 76 | Fyra förskjutna ackordstoner, glasklara anslag och en flöjt som kommer in i takt 4. |

Lyssna på [Side Street](audio/Side-Street.mp3), [Switchyard](audio/Switchyard.mp3) eller [Pale Orbit](audio/Pale-Orbit.mp3). Varje låt består av fyra patterns på fyra takter vardera. MP3-filerna spelar ett varv med justerad toppnivå och en kort uttoning. I Synthen går låtarna runt.

## Prova noderna

Välj ett spår och tryck F2 för att redigera dess patch. F5 startar och stoppar låten även i patchvyn. För att använda en nod i en ny tom patch, välj **Library → Load Node** och öppna filen från `nodes`. Noderna har egna stereoutgångar.

- **Club Stab** spelar ett mollackord med ett anslag. Höj Tone för mer sågtand.
- **Tunnel Bass** använder två lätt snedstämda oscillatorer. Tone styr fasmodulationen. Prova C-2.
- **Ice Drops** har olika övertoner i vänster och höger kanal. Prova enstaka toner runt C-5.
- **Soft Bus** är en stereoeffekt för en FX-patch. Drive styr mättnaden och Width styr stereobredden. Vid 0,5 är bredden oförändrad före mättnaden. Alla tre låtarna använder den på Master.
