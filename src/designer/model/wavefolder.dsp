in l;
in r;
out left;
out right;
param drive "Drive" [1, 32] = 3;
param bias "Bias %" [-100, 100];
param mix "Mix %" [0, 100] = 100;
modin drivemod "Drive Mod";

fn fold(x) { return 1.0 - abs(4.0 * fract((x + 1.0) * 0.25) - 2.0); }
float gain;
float wet;

gain = drive * exp2(min(4.0, max(-4.0, drivemod)));
wet = mix / 100.0;
left = l * (1.0 - wet) + fold(l * gain + bias / 100.0) * wet;
right = r * (1.0 - wet) + fold(r * gain + bias / 100.0) * wet;
