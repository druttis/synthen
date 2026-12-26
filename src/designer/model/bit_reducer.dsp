in l;
in r;
out left;
out right;
param bits "Bits" [2, 16] = 8;
param mix "Mix %" [0, 100] = 100;
modin bitsmod "Bits Mod";

fn quant(x, s) { return min(s - 1.0, max(-s, floor(x * s + 0.5))) / s; }
float steps;
float wet;

steps = exp2(min(16.0, max(2.0, floor(bits + 8.0 * bitsmod + 0.5))) - 1.0);
wet = mix / 100.0;
left = l * (1.0 - wet) + quant(l, steps) * wet;
right = r * (1.0 - wet) + quant(r, steps) * wet;
