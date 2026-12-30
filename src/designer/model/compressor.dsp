in l;
in r;
out left;
out right;
param u8 threshold label "Threshold %" range 1, 100 default 50;
param u8 ratio label "Ratio" range 1, 20 default 4;
param u16 attack label "Attack ms" range 1, 500 default 10;
param u16 release label "Release ms" range 1, 5000 default 100;
param u8 mix label "Mix %" range 0, 100 default 100;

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
