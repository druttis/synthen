enum Mode {
    HardClip label "Hard Clip",
    SoftClip label "Soft Clip",
    Asymmetric,
    Foldback,
    Rectify
};
in l;
in r;
out left;
out right;
param Mode mode label "Mode";
param u8 drive label "Drive" range 1, 32 default 4;
param u8 level label "Level %" range 0, 100 default 50;
param u8 mix label "Mix %" range 0, 100 default 100;
in drivemod "Drive Mod";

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
if mode == Mode.HardClip { a = clip(a); b = clip(b); }
if mode == Mode.SoftClip { a = soft(a); b = soft(b); }
if mode == Mode.Asymmetric {
    a = soft(max(a, a * 0.5));
    b = soft(max(b, b * 0.5));
}
if mode == Mode.Foldback { a = fold(a); b = fold(b); }
if mode == Mode.Rectify { a = abs(clip(a)); b = abs(clip(b)); }
dry = 1.0 - mix / 100.0;
wet = (mix / 100.0) * (level / 100.0);
left = l * dry + a * wet;
right = r * dry + b * wet;
