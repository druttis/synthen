in l;
in r;
out left;
out right;
param low "Low dB" [-24, 24] = 0;
param mid "Mid dB" [-24, 24] = 0;
param high "High dB" [-24, 24] = 0;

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
