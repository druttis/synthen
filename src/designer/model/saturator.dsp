in l;
in r;
out left;
out right;
param drive "Drive" [1, 32] = 2;
param warmth "Warmth %" [0, 100] = 50;
param mix "Mix %" [0, 100] = 100;
modin drivemod "Drive Mod";

fn cubic(u) { return u * (1.5 - 0.5 * u * u); }
fn saturate(x, w) {
    return (1.0 - w) * (x / (1.0 + abs(x))) + w * cubic(min(1.0, max(-1.0, x)));
}
float gain;
float wet;
float tone;

gain = drive * exp2(min(4.0, max(-4.0, drivemod)));
wet = mix / 100.0;
tone = warmth / 100.0;
left = l * (1.0 - wet) + saturate(l * gain, tone) * wet;
right = r * (1.0 - wet) + saturate(r * gain, tone) * wet;
