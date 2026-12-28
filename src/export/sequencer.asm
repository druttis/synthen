; The render entry point clears this state, including all voice flags.
; A track slot stores four bytes (active, gate, trigger, note) and
; an extra float only when the song uses velocity data.
; The DSP storage addressed by render_section survives slot reuse.
%ifdef SEQ_SPECIALIZED
%if MAX_VOICES = 1 && NUM_TRACKS
%define SINGLE_VOICE 1
%elif MAX_VOICES > 1 && (MAX_VOICES & (MAX_VOICES - 1)) = 0
%define SEQ_MASK_WRAP 1
%endif
%endif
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
%if NUM_FEEDBACK
seq_left:       resd 1
%define SEQ_LEFT dword [seq_left]
%else
; EBP holds the sample counter after the event pass.
%define SEQ_LEFT ebp
%endif
%if SEQ_REM
seq_fraction:   resd 2
%endif
%if NUM_TRACKS
%ifndef SINGLE_VOICE
seq_held:       resd NUM_TRACKS
%endif
%if MAX_VOICES > 1
seq_next:       resd NUM_TRACKS
%endif
seq_voices:     resb NUM_TRACKS * MAX_VOICES * SEQ_SLOT
%endif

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
%if NUM_TRACKS || NUM_LANES > 1
%ifdef FX_MONO
fx_half: dd 0.5
%endif
seq_send:
%ifdef FX_SEND
    imul ecx, eax, PATCH_BYTES + LANE_BYTES
    syn_read ecx, sections + PATCH_BYTES + ecx, LANE_BYTES
    shr ecx, 1
%ifdef FX_MONO
    jnc .stereo
    ; ESI points at the completed and sanitized track pair on the
    ; stack. Last Track has already taken its copy. Reuse that scratch
    ; word to round the sum and scaled sample before accumulating.
    fld dword [esi]
    fadd dword [esi+4]
%ifndef EXTENDED_PRECISION
    fstp dword [esi]
    fld dword [esi]
%endif
    fmul dword [fx_half]
%ifndef EXTENDED_PRECISION
    fstp dword [esi]
    fld dword [esi]
%endif
    fadd dword [lane_inputs+ecx*4]
    fstp dword [lane_inputs+ecx*4]
    ret
.stereo:
%endif
    seq_add_pair lane_inputs + ecx*4, esi
%elif NUM_LANES > 1
    imul ecx, eax, PATCH_BYTES + LANE_BYTES
    syn_read ecx, sections + PATCH_BYTES + ecx, LANE_BYTES
    seq_add_pair lane_inputs + ecx*8, esi
%else
    seq_add_pair lane_inputs, esi
%endif
    ret
%endif

; EDI = caller's interleaved stereo buffer. Each row begins with a single
; event pass over all tracks, independent of the chosen block boundaries.
seq_render:
%ifdef USE_VELOCITY
%if !NUM_FULL_PATTERNS
    mov dword [frame_velocity], 0x3f800000
%endif
%endif
.row:
%if NUM_TRACKS
    mov ebx, [seq_row]
    mov ebp, ebx
    and ebp, BLOCK_ROWS - 1
%if BLOCK_ROWS > 1
    shr ebx, BLOCK_SHIFT                 ; index in track-major sequences
%endif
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
%ifdef SINGLE_VOICE
    ; A new note overwrites the slot. OFF only triggers on a held gate.
    mov ecx, esi
%ifndef SEQ_NO_OFF
    cmp dl, 121
    jne .note_on
    cmp byte [ecx + 1], 0
    je .next_track
    mov word [ecx + 1], 0x0100
    jmp .next_track
.note_on:
%endif
%else
    xor ecx, ecx
    xchg ecx, [seq_held + eax*4]
    test ecx, ecx
    jz .released
    mov word [ecx + 1], 0x0100           ; gate off, trigger on
.released:
%ifndef SEQ_NO_OFF
    cmp dl, 121
    je .next_track                       ; OFF never advances round robin
%endif
%if MAX_VOICES > 1
    mov ecx, [seq_next + eax*4]
    push ecx
    inc ecx
%ifdef SEQ_MASK_WRAP
    and ecx, MAX_VOICES - 1
%else
    cmp ecx, MAX_VOICES
    jb .allocated
    xor ecx, ecx
.allocated:
%endif
    mov [seq_next + eax*4], ecx
    pop ecx
    lea ecx, [esi + ecx*SEQ_SLOT]
%else
    mov ecx, esi
%endif
    mov [seq_held + eax*4], ecx
%endif
    mov dword [ecx], 0x010101            ; note-on wins on immediate reuse
%ifdef USE_NOTE
    mov [ecx + 3], dl
%endif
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
%endif

    ; Carry the rational remainder instead of rounding each row duration.
    ; The carry count after n rows is floor(n * SEQ_REM / SEQ_DEN).
    mov SEQ_LEFT, SEQ_WHOLE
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
    inc SEQ_LEFT
%endif
.sample:
    push edi
    xor eax, eax
    mov edi, lane_inputs
%ifndef FX_WORDS
%define FX_WORDS (NUM_LANES * 2)
%endif
%ifdef ACCUM_WORDS
    mov ecx, FX_WORDS + ACCUM_WORDS
%else
    mov ecx, FX_WORDS
%endif
    rep stosd
    pop edi
    ; PRE_SAMPLE
%if NUM_TRACKS
%ifdef TRACK_AUDIO_IN
    mov [frame_input], eax
    mov [frame_input + 4], eax
%endif
    mov esi, seq_voices
.track:
    hist_section
%ifdef HAS_GLOBALS
    call render_globals
%endif
    xor ebx, ebx
    push ebx                             ; right and left track accumulators
    push ebx
.voice:
    cmp byte [esi], 0
    je .next_voice
    movzx ecx, byte [esi + 1]
    mov [frame_gate], ecx
    hist_voice
%ifdef USE_TRIGGER
    movzx ecx, byte [esi + 2]
    mov [frame_trigger], ecx
%endif
%ifdef USE_NOTE
    movzx ecx, byte [esi + 3]
    mov [frame_note], ecx
%endif
%if NUM_FULL_PATTERNS
    mov ecx, [esi + 4]
    mov [frame_velocity], ecx
%endif
    call render_section
    hist_save_voice
    mov ecx, [frame_active]
    mov [esi], cl
%ifdef USE_TRIGGER
    mov byte [esi + 2], 0
%endif
    seq_add_pair esp, frame_output
.next_voice:
    add esi, SEQ_SLOT
%ifndef SINGLE_VOICE
    inc ebx
    cmp ebx, MAX_VOICES
    jb .voice
%endif

    ; Drop non-finite track sums per channel, as in the Rust transport.
    push esi
    lea esi, [esp + 4]
    mov ecx, 2
.check_track:
    mov edx, [esi + ecx*4 - 4]
    add edx, edx                         ; discard sign, expose exponent
    cmp edx, 0xff000000
    jb .finite
    mov dword [esi + ecx*4 - 4], 0
.finite:
    loop .check_track
    hist_save_track
    call seq_send
    pop esi
    add esp, 8
    inc eax
    cmp eax, NUM_TRACKS
    jb .track
%endif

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
%ifndef SEQ_SKIP_NOTE
%ifdef USE_NOTE
    mov [frame_note], ebx
%endif
%endif
%ifndef SEQ_SKIP_TRIGGER
%ifdef USE_TRIGGER
    mov [frame_trigger], ebx
%endif
%endif
%ifndef SEQ_SKIP_GATE
    mov dword [frame_gate], 1
%endif
%ifndef SEQ_SKIP_VELOCITY
%if NUM_FULL_PATTERNS
    mov dword [frame_velocity], 0x3f800000
%endif
%endif
.lane:
    hist_section
%ifdef HAS_GLOBALS
    call render_globals
%endif
%ifdef SEQ_SPECIALIZED
    ; ESI is dead after the track and delayed-send loops. DF is clear.
    push edi
    mov edi, frame_input
    lea esi, [lane_inputs + eax*8 - NUM_TRACKS*8]
    movsd
    movsd
    pop edi
%else
    mov ecx, [lane_inputs + eax*8 - NUM_TRACKS*8]
    mov [frame_input], ecx
    mov ecx, [lane_inputs + eax*8 - NUM_TRACKS*8 + 4]
    mov [frame_input + 4], ecx
%endif
    call render_section
    hist_stage_lane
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
    hist_publish
    mov esi, frame_output
    movsd
    movsd
    dec SEQ_LEFT
    jnz .sample
    inc dword [seq_row]
    cmp dword [seq_row], SONG_ROWS
    jb .row
    ret
