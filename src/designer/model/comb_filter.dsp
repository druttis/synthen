in l;
in r;
out left;
out right;
param time "Time ms" [1, 100] = 10;
param feedback "Feedback %" [-95, 95] = 50;
param mix "Mix %" [0, 100] = 50;

float bufL[8192];
float bufR[8192];
int pos;
int tap;
float wetL;
float wetR;
float wet;

tap = pos - max(1, min(8192, int(SR * time / 1000.0 + 0.5)));
if tap < 0 { tap += 8192; }
wetL = bufL[tap];
wetR = bufR[tap];

bufL[pos] = l + wetL * (feedback / 100.0);
bufR[pos] = r + wetR * (feedback / 100.0);
pos += 1;
if pos == 8192 { pos = 0; }

wet = mix / 100.0;
left = l * (1.0 - wet) + wetL * wet;
right = r * (1.0 - wet) + wetR * wet;
