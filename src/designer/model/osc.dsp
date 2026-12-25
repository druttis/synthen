in ratio = 1;
in level = 1;
param wave;
in phasemod;
param semitones;
param cents;
param offset;
out value;
nin note;
gtin gate, trigger;
float phase;
float freq;
float p;

if gate && trigger { phase = offset * random(); }
freq = 440 * ratio * exp2((note - 58 + floor(semitones + 0.5) + cents / 100) / 12);
phase = fract(phase + freq * DT);
p = fract(phase + phasemod);
if wave < 0.5 { value = sin(TAU * p) * level; }
else { value = (p * 2 - 1) * level; }
