in x;
param low "Low %" [-100, 100] = -100;
param high "High %" [-100, 100] = 100;
out value;
value = min(max(low, high) / 100.0, max(min(low, high) / 100.0, x));
