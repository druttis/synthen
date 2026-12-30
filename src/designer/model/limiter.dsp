in l;
in r;
out left;
out right;
param u8 ceiling label "Ceiling %" range 1, 100 default 95;
param u16 release label "Release ms" range 1, 5000 default 100;

float gain = 1;
float residue;
float previous;
float peak;
float limit;
float target;

peak = max(abs(l), abs(r));
limit = ceiling / 100.0;
target = 1;
if peak > limit { target = limit / peak; }
if target < gain {
    gain = target;
    residue = 0;
} else {
    // Carry sub-ULP steps so long releases can still reach unity.
    previous = gain;
    residue += (target - gain) * (1.0 - exp2(-1000.0 * DT / release));
    gain += residue;
    residue -= gain - previous;
}
// Roundoff in the division and product must not exceed the ceiling.
left = min(limit, max(-limit, l * gain));
right = min(limit, max(-limit, r * gain));
