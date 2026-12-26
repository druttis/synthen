in fm;
param ratio "Ratio" [1, 16] = 1;
param index "Index" [0, 16] = 1;
out value;
nin note;
gtin gate, trigger;
int phase;

if gate && trigger { phase = 0; }
phase = phaseadd(phase, 440 * ratio * exp2((note - 58) / 12.0) * DT);
value = phasesin(phaseadd(phase, fm * index));
