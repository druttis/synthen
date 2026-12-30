in l;
in r;
out left;
out right;
param u8 drive label "Drive" range 1, 32 default 2;
param u8 warmth label "Warmth %" range 0, 100 default 50;
param u8 mix label "Mix %" range 0, 100 default 100;
in drivemod "Drive Mod";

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
