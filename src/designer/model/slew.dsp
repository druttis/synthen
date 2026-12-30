in x;
param u16 time label "Time ms" range 1, 5000 default 50;
out value;
float step;

step = 1000.0 / (SR * time);
value = min(value + step, max(value - step, x));
