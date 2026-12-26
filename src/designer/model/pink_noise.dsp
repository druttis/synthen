out value;
float white;
float slow;
float middle;
float fast;

white = random();
slow = 0.998 * slow + 0.002 * white;
middle = 0.96 * middle + 0.04 * white;
fast = 0.6 * fast + 0.4 * white;
value = 0.78 * slow + 0.16 * middle + 0.045 * fast + 0.015 * white;
