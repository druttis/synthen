in x;
param time "Time ms" [1, 5000] = 50;
out value;
float step;

step = 1000.0 / (SR * time);
value = min(value + step, max(value - step, x));
