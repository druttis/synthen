in l;
in r;
out left;
out right;
param u16 rate label "Rate x0.01 Hz" range 0, 1000 default 50;
param u8 depth label "Depth %" range 0, 100 default 50;
param u8 mix label "Mix %" range 0, 100 default 50;

int phase;
float a;
float memL1;
float memR1;
float memL2;
float memR2;
float stageL;
float stageR;
float wetL;
float wetR;
float wet;

a = 0.5 + 0.45 * (depth / 100.0) * phasesin(phase);
phase = phaseadd(phase, rate * 0.01 * DT);

stageL = memL1 - a * l;
stageR = memR1 - a * r;
memL1 = l + a * stageL;
memR1 = r + a * stageR;
wetL = memL2 - a * stageL;
wetR = memR2 - a * stageR;
memL2 = stageL + a * wetL;
memR2 = stageR + a * wetR;

wet = mix / 100.0;
left = l * (1.0 - wet) + wetL * wet;
right = r * (1.0 - wet) + wetR * wet;
