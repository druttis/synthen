param u8 spread label "Spread" range 0, 100 default 12;
out value;
int low;
int center;
int high;
float step;

if $gate && $trigger {
    low = 0;
    center = 0;
    high = 0;
}
step = $rate;
low = phaseadd(low, step * exp2(-spread / 1200.0));
center = phaseadd(center, step);
high = phaseadd(high, step * exp2(spread / 1200.0));
value = (phasesaw(low) + phasesaw(center) + phasesaw(high)) / 3.0;
