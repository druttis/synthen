in x;
param i8 low label "Low %" range -100, 100 default -100;
param i8 high label "High %" range -100, 100 default 100;
out value;
value = min(max(low, high) / 100.0, max(min(low, high) / 100.0, x));
