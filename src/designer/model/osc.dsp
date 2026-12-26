nparam ratio "Ratio" [0, 16] = 1;
param level = 1;
param wave "Wave" ["Sine", "Saw"];
modin phasemod "Phase Mod";
param semitones "Semitones" [-24, 24];
param cents "Cents" [-100, 100];
nparam offset "Offset" [0, 1];
modin ratiomod "Ratio Mod";
out value;
nin note;
gtin gate, trigger;
int phase;
float freq;

if gate && trigger { phase = phaseadd(0, offset * random()); }
freq = 440 * (ratio * 16) * exp2((note - 58 + semitones + cents / 100.0) / 12.0 + min(32, max(-32, ratiomod)));
phase = phaseadd(phase, freq * DT);
if wave == 0 { value = phasesin(phaseadd(phase, phasemod)) * level; }
else { value = phasesaw(phaseadd(phase, phasemod)) * level; }
