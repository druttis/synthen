in signal;
param cutoff "Cutoff Hz" [20, 20000] = 2400;
nparam q "Resonance" [0, 1] = 0.09375;
param mode "Mode" ["LP", "HP", "BP", "NOTCH"];
modin fm "Freq Mod";
modin rm "Res Mod";
out value;
float s1;
float s2;
float angle;
float g;
float k;
float hp;
float bp;
float lp;

angle = min(16, max(-16, fm * 4));
angle = PI * min(0.49, max(20, cutoff * exp2(angle)) * DT);
g = sin(angle) / sin(PI * 0.5 - angle);
k = min(6, max(0, (q + rm) * (128.0 / 24.0)));
k = 1 / min(20, 0.5 * exp2(k));
hp = (signal - (g + k) * s1 - s2) / (1 + g * (g + k));
bp = g * hp + s1;
lp = g * bp + s2;
s1 = 2 * bp - s1;
s2 = 2 * lp - s2;
if mode == 0 { value = lp; }
else { if mode == 1 { value = hp; }
else { if mode == 2 { value = bp; }
else { value = lp + hp; } } }
