enum Mode { LP, HP, BP, NOTCH };
in signal;
param u16 cutoff label "Cutoff Hz" range 20, 20000 default 2400;
param f32 q label "Resonance" range 0, 1 default 0.09375;
param Mode mode label "Mode";
in fm "Freq Mod";
in rm "Res Mod";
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
if mode == Mode.LP { value = lp; }
else { if mode == Mode.HP { value = hp; }
else { if mode == Mode.BP { value = bp; }
else { value = lp + hp; } } }
