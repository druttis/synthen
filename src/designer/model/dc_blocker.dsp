in l;
in r;
out left;
out right;
param u8 cutoff label "Cutoff Hz" range 1, 200 default 20;

float prevL;
float prevR;
float pole;

// 2 * PI / ln(2) converts the pole to base two.
pole = exp2(-9.06472028 * cutoff * DT);
left = l - prevL + pole * left;
right = r - prevR + pole * right;
prevL = l;
prevR = r;
