in a;
in b;
param u8 mix label "Mix %" range 0, 100 default 50;
out value;
value = a * ((100 - mix) / 100.0) + b * (mix / 100.0);
