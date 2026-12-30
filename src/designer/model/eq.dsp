in l;
in r;
out left;
out right;
param i8 low label "Low dB" range -24, 24;
param i8 mid label "Mid dB" range -24, 24;
param i8 high label "High dB" range -24, 24;

float slow;
float fast;
float slowL;
float slowR;
float fastL;
float fastR;
float bass;
float middle;
float treble;

slow = exp2(-9.06472028 * 250 * DT);
fast = exp2(-9.06472028 * 4000 * DT);
slowL = l + (slowL - l) * slow;
slowR = r + (slowR - r) * slow;
fastL = l + (fastL - l) * fast;
fastR = r + (fastR - r) * fast;

// Add only the gain corrections so a flat EQ passes the original samples.
bass = exp2(low / 6.0206) - 1.0;
middle = exp2(mid / 6.0206) - 1.0;
treble = exp2(high / 6.0206) - 1.0;
left = l + bass * slowL + middle * (fastL - slowL) + treble * (l - fastL);
right = r + bass * slowR + middle * (fastR - slowR) + treble * (r - fastR);
