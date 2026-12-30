enum Mode { Delay, Reverb };
// Stereo delay / four-line feedback reverb. Time is in ms.
in l;
in r;
out left;
out right;
param Mode mode label "Mode";
param u16 time label "Time ms" range 1, 1000 default 250;
param f32 feedback label "Feedback" range 0, 1 default 0.625;
param f32 damp label "Damp" range 0, 1 default 0.375;
param f32 mix label "Mix" range 0, 1 default 0.375;

// Two long rings or four short ones in the same storage.
float buf[96000];
int pa;
int pb;
int pc;
int pd;
float a;
float b;
float c;
float d;
float fa;
float fb;
float fc;
float fd;
float wetL;
float wetR;
float gain;
float tone;
float wet;

tone = min(damp, 0.984375);
wet = mix;
if mix >= 0.9921875 { wet = 1; }

// Export folds each fixed tap length before generating the ring checks.
if mode == Mode.Delay {
    gain = min(feedback, 0.984375);
    if pa >= max(1, min(48000, int(SR * time / 1000.0 + 0.5))) { pa = 0; }
    a = buf[pa];
    b = buf[48000 + pa];
    fa = a + tone * (fa - a);
    fb = b + tone * (fb - b);
    buf[pa] = l + gain * fa;
    buf[48000 + pa] = r + gain * fb;
    pa += 1;
    wetL = a;
    wetR = b;
} else {
    // Unequal travel times break up periodic echoes.
    if pa >= max(1, min(24000, int(SR * time / 1000.0 * 0.1131 + 0.5))) { pa = 0; }
    if pb >= max(1, min(24000, int(SR * time / 1000.0 * 0.1379 + 0.5))) { pb = 0; }
    if pc >= max(1, min(24000, int(SR * time / 1000.0 * 0.1673 + 0.5))) { pc = 0; }
    if pd >= max(1, min(24000, int(SR * time / 1000.0 * 0.1931 + 0.5))) { pd = 0; }
    a = buf[pa];
    b = buf[48000 + pb];
    c = buf[24000 + pc];
    d = buf[72000 + pd];
    fa = a + tone * (fa - a);
    fb = b + tone * (fb - b);
    fc = c + tone * (fc - c);
    fd = d + tone * (fd - d);

    // Normalized Hadamard matrix preserves energy before attenuation.
    gain = min(feedback, 0.984375) * 0.5;
    buf[pa] = l + gain * (fa + fb + fc + fd);
    buf[48000 + pb] = r + gain * (fa - fb + fc - fd);
    buf[24000 + pc] = l + gain * (fa + fb - fc - fd);
    buf[72000 + pd] = r + gain * (fa - fb - fc + fd);
    pa += 1;
    pb += 1;
    pc += 1;
    pd += 1;
    wetL = (a + c) * 0.5;
    wetR = (b + d) * 0.5;
}

left = (1.0 - wet) * l + wet * wetL;
right = (1.0 - wet) * r + wet * wetR;
