; One persistent slot (active, gate, trigger, note) per track. The caller
; clears the render BSS and supplies EDI = interleaved stereo destination.
section .bss
%if MONO_INC > 0
seq_fraction: resd 1
%endif
seq_voices: resd NUM_TRACKS
%ifdef MONO_SAMPLE
    resd 1                ; master controls
%endif
