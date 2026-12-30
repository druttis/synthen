in l;
in r;
out left;
out right;
param u16 rate label "Rate x0.01 Hz" range 0, 1000 default 50;
param u8 depth label "Depth %" range 0, 100 default 50;
param i8 feedback label "Feedback %" range -95, 95 default 50;
param u8 mix label "Mix %" range 0, 100 default 50;

float bufL[8192];
float bufR[8192];
int pos;
int tap;
float wetL;
float wetR;
float wet;
int phase;
int older;
float modulation;
float delay;
float part;

modulation = 1.9 * (depth / 100.0) * phasesin(phase);
phase = phaseadd(phase, rate * 0.01 * DT);

delay = min(8191.0, max(1.0, (2.0 + modulation) * SR / 1000.0));
tap = pos - int(delay);
if tap < 0 { tap += 8192; }
older = tap - 1;
if older < 0 { older = 8191; }
part = fract(delay);
wetL = bufL[tap] * (1.0 - part) + bufL[older] * part;

delay = min(8191.0, max(1.0, (2.0 - modulation) * SR / 1000.0));
tap = pos - int(delay);
if tap < 0 { tap += 8192; }
older = tap - 1;
if older < 0 { older = 8191; }
part = fract(delay);
wetR = bufR[tap] * (1.0 - part) + bufR[older] * part;

bufL[pos] = l + wetL * (feedback / 100.0);
bufR[pos] = r + wetR * (feedback / 100.0);
pos += 1;
if pos == 8192 { pos = 0; }

wet = mix / 100.0;
left = l * (1.0 - wet) + wetL * wet;
right = r * (1.0 - wet) + wetR * wet;
