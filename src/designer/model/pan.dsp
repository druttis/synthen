in x;
param pan "Pan" [-100, 100] = 0;
out left;
out right;
left = x * ((100 - pan) / 200.0);
right = x * ((100 + pan) / 200.0);
