in l;
in r;
out left;
out right;
param u8 drive label "Drive" range 1, 32 default 3;
param i8 bias label "Bias %" range -100, 100;
param u8 mix label "Mix %" range 0, 100 default 100;
in drivemod "Drive Mod";

fn fold(x) { return 1.0 - abs(4.0 * fract((x + 1.0) * 0.25) - 2.0); }
float gain;
float wet;

gain = drive * exp2(min(4.0, max(-4.0, drivemod)));
wet = mix / 100.0;
left = l * (1.0 - wet) + fold(l * gain + bias / 100.0) * wet;
right = r * (1.0 - wet) + fold(r * gain + bias / 100.0) * wet;
