; One persistent slot (active, gate, trigger, note) per track. The caller
; clears the render BSS and supplies EDI = interleaved stereo destination.
section .bss
%if MONO_INC > 0
seq_fraction: resd 1
%endif
seq_voices: resd NUM_TRACKS

section .text
seq_render:
%ifdef USE_VELOCITY
    mov dword [frame_velocity], 0x3f800000
%endif
    xor eax, eax
.row:
    push eax
    mov ebx, eax
%if BLOCK_ROWS > 1
    mov ebp, eax
    and ebp, BLOCK_ROWS-1
    shr ebx, BLOCK_SHIFT
%endif
    mov esi, seq_voices
%if NUM_TRACKS > 1
    xor eax, eax
%endif
.cell:
    syn_read ecx, sequences + ebx*PATTERN_BYTES, PATTERN_BYTES
%if BLOCK_ROWS > 1
    shl ecx, BLOCK_SHIFT
    add ecx, ebp
%endif
    mov dl, [note_pattern_pool+ecx]
    test dl, dl
    jz .next_track
%ifndef SEQ_NO_OFF
    cmp dl, 255
    jne .note_on
    cmp byte [esi+1], 0
    je .next_track
    mov word [esi+1], 0x0100
    jmp .next_track
.note_on:
%endif
    mov dword [esi], 0x010101
%ifdef USE_NOTE
    mov [esi+3], dl
%endif
.next_track:
%if NUM_TRACKS > 1
    add ebx, SEQUENCE_LENGTH
    add esi, 4
    inc eax
    cmp eax, NUM_TRACKS
    jb .cell
%endif
    mov ebx, frame_input
    mov ebp, MONO_WHOLE
%if MONO_INC > 0
    add dword [seq_fraction], MONO_INC
    adc ebp, 0
%endif
.sample:
    xor eax, eax
    mov [ebx], eax
    mov [ebx+4], eax
    mov esi, seq_voices
.track:
    cmp byte [esi], 0
    je .next_voice
    movzx ecx, byte [esi+1]
    mov [ebx+frame_gate-frame_input], ecx
%ifdef USE_TRIGGER
    movzx ecx, byte [esi+2]
    mov [ebx+frame_trigger-frame_input], ecx
    mov byte [esi+2], 0
%endif
%ifdef USE_NOTE
    movzx ecx, byte [esi+3]
    mov [ebx+frame_note-frame_input], ecx
%endif
    call render_section
    mov cl, [ebx+frame_active-frame_input]
    mov [esi], cl
    push byte 2
    pop ecx
.mix:
    ; Move the exponent to DL. Only NaN and infinity wrap it to zero.
    mov edx, [ebx+ecx*4+frame_output-frame_input-4]
    rol edx, 9
    inc dl
    jz .skip
    fld dword [ebx+ecx*4+frame_output-frame_input-4]
    fadd dword [ebx+ecx*4-4]
    fstp dword [ebx+ecx*4-4]
.skip:
    loop .mix
.next_voice:
    inc eax
%if NUM_TRACKS > 1
    add esi, 4
    cmp eax, NUM_TRACKS
    jb .track
%endif
    ; EAX now selects the master. Its stereo input is already complete.
    xor ecx, ecx
%ifdef USE_NOTE
    mov [ebx+frame_note-frame_input], ecx
%endif
%ifdef USE_TRIGGER
    mov [ebx+frame_trigger-frame_input], ecx
%endif
    inc ecx
    mov [ebx+frame_gate-frame_input], ecx
    call render_section
    lea esi, [ebx+frame_output-frame_input]
    movsd
    movsd
    dec ebp
    jnz .sample
    pop eax
    inc eax
    cmp eax, SONG_ROWS
    jb .row
    ret
