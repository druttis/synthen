in fm;
param u8 ratio label "Ratio" range 1, 16 default 1;
param u8 index label "Index" range 0, 16 default 1;
out value;
int phase;

if $gate && $trigger { phase = 0; }
phase = phaseadd(phase, ratio * $rate);
value = phasesin(phaseadd(phase, fm * index));
