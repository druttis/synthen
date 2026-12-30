param u8 spread label "Spread" range 0, 100 default 12;
out value;
nin note;
gtin gate, trigger;
int low;
int center;
int high;
float step;

if gate && trigger {
    low = 0;
    center = 0;
    high = 0;
}
step = 440 * exp2((note - 58) / 12.0) * DT;
low = phaseadd(low, step * exp2(-spread / 1200.0));
center = phaseadd(center, step);
high = phaseadd(high, step * exp2(spread / 1200.0));
value = (phasesaw(low) + phasesaw(center) + phasesaw(high)) / 3.0;
