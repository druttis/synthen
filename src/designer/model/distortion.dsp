in l;
in r;
out left;
out right;
param mode "Mode" ["Hard Clip", "Soft Clip", "Asymmetric", "Foldback", "Rectify"];
param drive "Drive" [1, 32] = 4;
param level "Level %" [0, 100] = 50;
param mix "Mix %" [0, 100] = 100;
modin drivemod "Drive Mod";

fn clip(x) { return min(1.0, max(-1.0, x)); }
fn soft(x) { return x / (1.0 + abs(x)); }
fn fold(x) { return 1.0 - abs(4.0 * fract((x + 1.0) * 0.25) - 2.0); }
float gain;
float a;
float b;
float wet;
float dry;

gain = drive * exp2(min(4.0, max(-4.0, drivemod)));
a = l * gain;
b = r * gain;
if mode == 0 { a = clip(a); b = clip(b); }
if mode == 1 { a = soft(a); b = soft(b); }
if mode == 2 {
    a = soft(max(a, a * 0.5));
    b = soft(max(b, b * 0.5));
}
if mode == 3 { a = fold(a); b = fold(b); }
if mode == 4 { a = abs(clip(a)); b = abs(clip(b)); }
dry = 1.0 - mix / 100.0;
wet = (mix / 100.0) * (level / 100.0);
left = l * dry + a * wet;
right = r * dry + b * wet;
