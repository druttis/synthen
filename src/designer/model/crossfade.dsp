in a;
in b;
param mix "Mix %" [0, 100] = 50;
out value;
value = a * ((100 - mix) / 100.0) + b * (mix / 100.0);
