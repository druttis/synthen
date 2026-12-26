in l;
in r;
out left;
out right;
param threshold "Threshold %" [1, 100] = 50;
param ratio "Ratio" [1, 20] = 4;
param attack "Attack ms" [1, 500] = 10;
param release "Release ms" [1, 5000] = 100;
param mix "Mix %" [0, 100] = 100;

float gain = 1;
float residue;
float previous;
float peak;
float limit;
float target;
float scale;

// Link both channels to the louder peak. Times specify half-lives.
peak = max(abs(l), abs(r));
limit = threshold / 100.0;
target = 1;
if peak > limit && ratio > 1 {
    target = (limit + (peak - limit) / ratio) / peak;
}
// Carry sub-ULP steps so long releases can still reach unity.
previous = gain;
if target < gain {
    residue += (target - gain) * (1.0 - exp2(-1000.0 * DT / attack));
} else {
    residue += (target - gain) * (1.0 - exp2(-1000.0 * DT / release));
}
gain += residue;
residue -= gain - previous;
scale = (1.0 - mix / 100.0) + gain * (mix / 100.0);
left = l * scale;
right = r * scale;
