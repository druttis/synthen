in signal;
in cutoff = 2400;
in q = 0.70710677;
param mode;
out value;
float s1;
float s2;
float angle;
float g;
float k;
float hp;
float bp;
float lp;

angle = PI * min(0.49, max(0, cutoff * DT));
g = sin(angle) / sin(PI * 0.5 - angle);
k = 1 / max(0.5, min(20, q));
hp = (signal - (g + k) * s1 - s2) / (1 + g * (g + k));
bp = g * hp + s1;
lp = g * bp + s2;
s1 = 2 * bp - s1;
s2 = 2 * lp - s2;
if mode < 0.5 { value = lp; }
else { if mode < 1.5 { value = hp; }
else { if mode < 2.5 { value = bp; }
else { value = lp + hp; } } }
