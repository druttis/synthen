in l;
in r;
out left;
out right;
param u8 bits label "Bits" range 2, 16 default 8;
param u8 mix label "Mix %" range 0, 100 default 100;
in bitsmod "Bits Mod";

fn quant(x, s) { return min(s - 1.0, max(-s, floor(x * s + 0.5))) / s; }
float steps;
float wet;

steps = exp2(min(16.0, max(2.0, floor(bits + 8.0 * bitsmod + 0.5))) - 1.0);
wet = mix / 100.0;
left = l * (1.0 - wet) + quant(l, steps) * wet;
right = r * (1.0 - wet) + quant(r, steps) * wet;
