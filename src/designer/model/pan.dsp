in x;
param i8 pan label "Pan" range -100, 100;
out left;
out right;
left = x * ((100 - pan) / 200.0);
right = x * ((100 + pan) / 200.0);
