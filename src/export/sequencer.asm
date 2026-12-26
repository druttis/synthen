; The render entry point clears this state, including all voice flags.
; A track slot stores four bytes (active, gate, trigger, note) and
; an extra float only when the song uses velocity data.
; The DSP storage addressed by render_section survives slot reuse.
%assign SEQ_DEN (BEATS_PER_MINUTE * ROWS_PER_BEAT)
%assign SEQ_WHOLE (SAMPLE_RATE * 60 / SEQ_DEN)
%assign SEQ_REM (SAMPLE_RATE * 60 - SEQ_WHOLE * SEQ_DEN)
%assign SEQ_MASTER (NUM_TRACKS + NUM_LANES - 1)
%if NUM_FULL_PATTERNS
%assign SEQ_SLOT 8
%else
%assign SEQ_SLOT 4
%endif

section .bss
seq_row:        resd 1
seq_left:       resd 1
%if SEQ_REM
seq_fraction:   resd 2
%endif
seq_mix:        resd 2
seq_held:       resd NUM_TRACKS
%if MAX_VOICES > 1
seq_next:       resd NUM_TRACKS
%endif
seq_voices:     resb NUM_TRACKS * MAX_VOICES * SEQ_SLOT

; Round both accumulators to f32 on every addition, in voice and send order.
%macro seq_add_pair 2
    fld dword [%1]
    fadd dword [%2]
    fstp dword [%1]
    fld dword [%1 + 4]
    fadd dword [%2 + 4]
    fstp dword [%1 + 4]
%endmacro

section .text
; EAX = section, ESI = stereo contribution. Destination IDs use lane order.
seq_send:
%if NUM_LANES > 1
    imul ecx, eax, PATCH_BYTES + LANE_BYTES
    syn_read ecx, sections + PATCH_BYTES + ecx, LANE_BYTES
    seq_add_pair lane_inputs + ecx*8, esi
%else
    seq_add_pair lane_inputs, esi
%endif
    ret

; EDI = caller's interleaved stereo buffer. Each row begins with a single
; event pass over all tracks, independent of the chosen block boundaries.
seq_render:
%if !NUM_FULL_PATTERNS
    mov dword [frame_velocity], 0x3f800000
%endif
.row:
    mov eax, [seq_row]
    xor edx, edx
    mov ecx, BLOCK_ROWS
    div ecx
    mov ebx, eax                         ; index in track-major sequences
    mov ebp, edx                         ; row within a block
    xor eax, eax
    mov esi, seq_voices
.cell:
    syn_read ecx, sequences + ebx*PATTERN_BYTES, PATTERN_BYTES
%if NUM_FULL_PATTERNS
%if NUM_NOTE_PATTERNS
    cmp ecx, NUM_NOTE_PATTERNS
    jb .notes
    sub ecx, NUM_NOTE_PATTERNS
%endif
    imul ecx, ecx, BLOCK_ROWS
    add ecx, ebp
    movzx edx, word [full_pattern_pool + ecx*2]
%if NUM_NOTE_PATTERNS
    jmp .event
%endif
%endif
%if NUM_NOTE_PATTERNS
.notes:
    imul ecx, ecx, BLOCK_ROWS
    add ecx, ebp
    movzx edx, byte [note_pattern_pool + ecx]
%endif
.event:
    test dl, dl
    jz .next_track
    mov ecx, [seq_held + eax*4]
    test ecx, ecx
    jz .released
    mov dword [seq_held + eax*4], 0
    mov word [ecx + 1], 0x0100           ; gate off, trigger on
.released:
    cmp dl, 121
    je .next_track                       ; OFF never advances round robin
%if MAX_VOICES > 1
    mov ecx, [seq_next + eax*4]
    lea ecx, [esi + ecx*SEQ_SLOT]
    inc dword [seq_next + eax*4]
    cmp dword [seq_next + eax*4], MAX_VOICES
    jb .allocated
    mov dword [seq_next + eax*4], 0
.allocated:
%else
    mov ecx, esi
%endif
    mov [seq_held + eax*4], ecx
    mov dword [ecx], 0x010101            ; note-on wins on immediate reuse
    mov [ecx + 3], dl
%if NUM_FULL_PATTERNS
    shr edx, 8
    jnz .velocity
    mov edx, 128
.velocity:
    push edx
    fild dword [esp]
    mov dword [esp], 128
    fidiv dword [esp]
    pop edx
    fstp dword [ecx + 4]
%endif
.next_track:
    add ebx, SEQUENCE_LENGTH
    add esi, MAX_VOICES * SEQ_SLOT
    inc eax
    cmp eax, NUM_TRACKS
    jb .cell

    ; Carry the rational remainder instead of rounding each row duration.
    ; The carry count after n rows is floor(n * SEQ_REM / SEQ_DEN).
    mov dword [seq_left], SEQ_WHOLE
%if SEQ_REM
    add dword [seq_fraction], SEQ_REM & 0xffffffff
%if SEQ_DEN > 0x7fffffff
    adc dword [seq_fraction + 4], SEQ_REM >> 32
    cmp dword [seq_fraction + 4], SEQ_DEN >> 32
    jb .sample
    ja .carry
%endif
    cmp dword [seq_fraction], SEQ_DEN & 0xffffffff
    jb .sample
.carry:
    sub dword [seq_fraction], SEQ_DEN & 0xffffffff
%if SEQ_DEN > 0x7fffffff
    sbb dword [seq_fraction + 4], SEQ_DEN >> 32
%endif
    inc dword [seq_left]
%endif
.sample:
    push edi
    xor eax, eax
    mov edi, lane_inputs
    mov ecx, NUM_LANES * 2
    rep stosd
    pop edi
    mov [frame_input], eax
    mov [frame_input + 4], eax
    mov esi, seq_voices
.track:
    xor ebx, ebx
    mov [seq_mix], ebx
    mov [seq_mix + 4], ebx
.voice:
    cmp byte [esi], 0
    je .next_voice
    movzx ecx, byte [esi + 1]
    mov [frame_gate], ecx
    movzx ecx, byte [esi + 2]
    mov [frame_trigger], ecx
    movzx ecx, byte [esi + 3]
    mov [frame_note], ecx
%if NUM_FULL_PATTERNS
    mov ecx, [esi + 4]
    mov [frame_velocity], ecx
%endif
    call render_section
    mov ecx, [frame_active]
    mov [esi], cl
    mov byte [esi + 2], 0
    seq_add_pair seq_mix, frame_output
.next_voice:
    add esi, SEQ_SLOT
    inc ebx
    cmp ebx, MAX_VOICES
    jb .voice

    ; Drop non-finite track sums per channel, as in the Rust transport.
    push esi
    mov esi, seq_mix
    mov ecx, 2
.check_track:
    mov edx, [esi + ecx*4 - 4]
    and edx, 0x7f800000
    cmp edx, 0x7f800000
    jne .finite
    mov dword [esi + ecx*4 - 4], 0
.finite:
    loop .check_track
    call seq_send
    pop esi
    inc eax
    cmp eax, NUM_TRACKS
    jb .track

    ; Add the previous sample's delayed sends before running any lane.
    xor ebx, ebx
%if NUM_FEEDBACK
    xor ebp, ebp
.feedback:
    syn_read eax, delayed_lanes + ebp*LANE_BYTES, LANE_BYTES
    add eax, NUM_TRACKS
    lea esi, [feedback_data + ebp*8]
    call seq_send
    inc ebp
    cmp ebp, NUM_FEEDBACK
    jb .feedback
    xor ebp, ebp
    mov eax, NUM_TRACKS
%endif
    mov [frame_note], ebx
    mov [frame_trigger], ebx
    mov dword [frame_gate], 1
%if NUM_FULL_PATTERNS
    mov dword [frame_velocity], 0x3f800000
%endif
.lane:
    mov ecx, [lane_inputs + eax*8 - NUM_TRACKS*8]
    mov [frame_input], ecx
    mov ecx, [lane_inputs + eax*8 - NUM_TRACKS*8 + 4]
    mov [frame_input + 4], ecx
    mov dword [frame_active], 1
    call render_section
%if NUM_LANES > 1
    cmp eax, SEQ_MASTER
    je .master
%if NUM_FEEDBACK
    ; The delayed lane list is sorted by execution index.
    cmp ebp, NUM_FEEDBACK
    jae .send
    syn_read ecx, delayed_lanes + ebp*LANE_BYTES, LANE_BYTES
    add ecx, NUM_TRACKS
    cmp ecx, eax
    jne .send
    mov edx, [frame_output]
    mov [feedback_data + ebp*8], edx
    mov edx, [frame_output + 4]
    mov [feedback_data + ebp*8 + 4], edx
    inc ebp
    jmp .next_lane
%endif
.send:
    mov esi, frame_output
    call seq_send
.next_lane:
    inc eax
    jmp .lane
.master:
%endif
    mov esi, frame_output
    movsd
    movsd
    dec dword [seq_left]
    jnz .sample
    inc dword [seq_row]
    cmp dword [seq_row], SONG_ROWS
    jb .row
    ret
