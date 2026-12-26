global int stepSeed = 17431;
global float history[2];
const float depth = 0.125;
fn curve(x) { return x / (1.0 + abs(x)) + 0.0625*x; }
fn random() {
    stepSeed = stepSeed * 125 + 1;
    history[0] = curve(float(stepSeed)/2147483648.0);
    history[1] = curve(history[0]);
    return curve(history[1]) * depth;
}
