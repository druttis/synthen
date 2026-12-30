in l;
in r;
out left;
out right;
param u16 rate label "Rate Hz" range 1, 65535 default 12000;
param u8 mix label "Mix %" range 0, 100 default 100;
in ratemod "Rate Mod";

float clock;
float heldL;
float heldR;
float wet;

// Keep the remainder when the sample rates do not divide evenly.
if clock <= 0 {
    heldL = l;
    heldR = r;
    clock += SR;
}
clock -= min(SR, rate * exp2(min(4.0, max(-4.0, ratemod))));
wet = mix / 100.0;
left = l * (1.0 - wet) + heldL * wet;
right = r * (1.0 - wet) + heldR * wet;
