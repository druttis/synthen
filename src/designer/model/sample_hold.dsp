in x;
in clock;
out value;
float previous;

if previous <= 0 && clock > 0 { value = x; }
previous = clock;
