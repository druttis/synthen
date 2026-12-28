# Fabriksbanken

Lyssna på [Relay Room (MP3)](../audio/Relay-Room.mp3) eller [Glass Harbor (MP3)](../audio/Glass-Harbor.mp3). Båda förhandslyssningarna kommer från Win32-spelaren med nivån höjd 6 dB inför MP3-kodningen.

Bygg aktuell källkod med `cargo run --release --locked` från projektets rot. Early Access 2 saknar flera av noderna som används här.

## Spela låtarna

Välj **Open Song** i trackern och tryck **F5**. Varje låt innehåller sina egna patchar. Du kan flytta låtfilen och ändra ljuden utan att påverka fabriksbanken.

| Låt | Lyssna efter |
|---|---|
| [Relay Room](../songs/Relay-Room.json) | Elektro med brutna trumrytmer i 136 BPM. I andra mönstret svarar en FM-melodi på de korta strängtonerna. Lyssna efter virvelfyllningen i Cutout och hur basen kommer tillbaka i Relay. |
| [Glass Harbor](../songs/Glass-Harbor.json) | Downtempo i 82 BPM. Två spår delar samma padpatch under den knäppta melodin. Trummorna kommer in i Tide. I sista takten lämnar melodin plats för klangen att dö ut. |

Tryck **F2** på ett spår för att ändra ljudet medan låten spelar. **F4** visar routingen. De melodiska spåren utom basen går via Wide Tape. Trummor och bas går direkt till Master, där Peak Guard behandlar hela mixen.

## Prova en patch i taget

Öppna patchvyn med **F2** och använd **Open Patch**. Dubbelklicka på en nod för att öppna dess reglage. Prova instrumenten med tangentbordet eller MIDI. För effekterna öppnar du först en FX-patch med **Edit** i routingvyn och laddar filen där.

| Patch | Prova att ändra |
|---|---|
| [Copper Bass](Copper-Bass.json) | Spela i lågt register. Sänk Freq Mod på SVF för ett mjukare anslag före distorsionen. |
| [Glass Lead](Glass-Lead.json) | Öka Decay på Pitch Envelope för att behålla FM-klangen längre. |
| [Dusk Pad](Dusk-Pad.json) | Håll ett ackord och ändra Spread på Supersaw. En gemensam tempo-LFO sveper filtret. |
| [Reed Pluck](Reed-Pluck.json) | Sänk Feedback på Karplus-Strong för en kortare strängklang. |
| [Ember Kick](Ember-Kick.json) | Ändra Amount på Pitch Envelope för att styra anslagets tonhöjd. |
| [Wire Snare](Wire-Snare.json) | Dubbelklicka på Mixer. Blanda ton och brus med A och B. |
| [Foil Hat](Foil-Hat.json) | Sänk Bits på Bit Reducer för en grövre hi-hat. |
| [Wide Tape](Wide-Tape.json) | Öka Mix på Chorus för att bredda stereobilden före Saturator. |
| [Peak Guard](Peak-Guard.json) | Sänk Threshold på Compressor. Limiter efteråt sätter taket för topparna. |

## Hitta fler noder

Välj **Instrument** och klicka på en kategori i panelen till vänster. Klicka i sökfältet och skriv för att söka inom kategorin. Välj nod med upp- och nedpil och infoga med **Enter**. Välj **All** för att söka i hela biblioteket igen.
