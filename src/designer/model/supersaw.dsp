param u8 spread label "Spread" range 0, 100 default 12;
out value;
float low;
float center;
float high;
float step;

if $gate && $trigger {
    low = 0;
    center = 0;
    high = 0;
}
step = $rate;
low = fract(low + step * exp2(-spread / 1200.0));
center = fract(center + step);
high = fract(high + step * exp2(spread / 1200.0));
value = ((2 * low - 1) + (2 * center - 1) + (2 * high - 1)) / 3.0;
