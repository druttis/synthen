; Synthen / Win32 song data. Assemble with nasm -f win32 song.asm
; cdecl void synthen_render(float *stereo) - 2 * SONG_SAMPLES floats. Master last.
%define SAMPLE_RATE 48000
%define BEATS_PER_MINUTE 125
%define ROWS_PER_BEAT 4
%define SONG_ROWS 128
%define SONG_SAMPLES 737280
%define NUM_TRACKS 2
%define MAX_VOICES 3
%define VOICE_WORDS 96156
%define BASE_BYTES 1
%define STRIDE_BYTES 1
%define ARRAY_BYTES 0
%define NUM_NOTE_PATTERNS 9
%define NUM_FULL_PATTERNS 0
%define BLOCK_ROWS 16
%define BLOCK_SHIFT 4
%define SEQUENCE_LENGTH 8
%define NUM_PATCHES 4
%define NUM_LANES 2
%define NUM_FEEDBACK 0
%define PATTERN_BYTES 1
%define PATCH_BYTES 1
%define LANE_BYTES 1
%define RANDOM_SEED 2654435769
%define OP_END 0
%define OP_NODE_0 1
%define OP_OSC OP_NODE_0
%define OP_NODE_1 2
%define OP_ADSR OP_NODE_1
%define OP_NODE_2 3
%define OP_MUL OP_NODE_2
%define OP_NODE_3 4
%define OP_SVF OP_NODE_3
%define OP_NODE_4 5
%define OP_MONO_OUT OP_NODE_4
%define OP_NODE_5 6
%define OP_AUDIO_IN OP_NODE_5
%define OP_NODE_6 7
%define OP_AUDIO_OUT OP_NODE_6
%define OP_NODE_7 8
%define OP_DELAY_REVERB OP_NODE_7
%define OP_ACTIVE 9
%define USE_SCALE 1
%define USE_RANDOM 1
; opcode-histogram: 0=4 1=4 2=4 3=2 4=1 5=2 6=2 7=2 8=1 9=2
; patch-bytes: 192
%define USE_NOTE 1
%define USE_VELOCITY 1
%define USE_TRIGGER 1
%define USE_SIN 1
%define USE_EXP2 1

section .data
sections:
    ; track 1
    db patch_0 - patches_data
    db 0
    ; track 2
    db patch_2 - patches_data
    db 1
    ; FX 0 (project lane 1)
    db patch_3 - patches_data
    db 1
    ; FX 1 (project lane 0)
    db patch_1 - patches_data
    db 0
sequences:
    db 0, 1, 2, 3, 4, 5, 6, 7
    db 8, 8, 8, 8, 8, 8, 8, 8
note_pattern_pool:
    db 37, 37, 56, 37, 56, 37, 37, 56, 37, 56, 37, 37, 56, 37, 56, 37
    db 37, 37, 54, 37, 54, 37, 37, 54, 37, 54, 37, 37, 54, 37, 54, 37
    db 37, 37, 49, 37, 49, 37, 37, 49, 37, 49, 37, 37, 49, 37, 49, 37
    db 37, 37, 57, 37, 57, 37, 37, 56, 37, 56, 37, 37, 54, 37, 54, 37
    db 42, 42, 56, 42, 56, 42, 42, 56, 42, 56, 42, 42, 56, 42, 56, 42
    db 42, 42, 54, 42, 54, 42, 42, 54, 42, 54, 42, 42, 54, 42, 54, 42
    db 42, 42, 49, 42, 49, 42, 42, 49, 42, 49, 42, 42, 49, 42, 49, 42
    db 45, 45, 57, 45, 57, 45, 45, 57, 47, 59, 47, 47, 59, 47, 59, 47
    db 34, 0, 0, 0, 34, 0, 0, 0, 34, 0, 0, 0, 34, 0, 0, 0
voice_bases:
    db 0, 90, 136, 135
voice_strides:
    db 30, 15, 0, 0
patches_data:
; stack links: 4
patch_0:
    db OP_OSC
    db 127, 3, 0, 0, 0, 0, 10, 215, 35, 189, 0, 0, 0, 0, 0, 4
    db 0, 1
    db OP_ADSR
    db 5, 48, 0, 0, 0, 154, 153, 153, 62, 0, 0, 150, 69, 129, 22, 0
    db 0, 0, 0
    db OP_OSC
    db 127, 11, 0, 0, 64, 193, 0, 0, 0, 0, 0, 0, 0, 0, 1, 12
    db OP_OSC
    db 127, 13, 0, 0, 0, 0, 10, 215, 35, 61, 0, 0, 0, 0, 0, 14
    db 1, 0
    db OP_MUL
    db 0
    db OP_ADSR
    db 16, 224, 1, 0, 0, 0, 0, 128, 63, 0, 0, 150, 69, 10, 18, 0
    db 0, 2, 0
    db OP_SVF
    db OP_MONO_OUT
    db 154, 153, 25, 62
    db OP_ACTIVE
    db 1, 5, 16
    db OP_END
; stack links: 1
patch_1:
    db OP_AUDIO_IN
    db 0, 1, 0
    db OP_AUDIO_OUT
    db 0
    db OP_END
; stack links: 3
patch_2:
    db OP_ADSR
    db 1, 48, 0, 0, 0, 0, 0, 128, 63, 0, 208, 17, 69, 167, 4, 0
    db 0, 0, 0
    db OP_OSC
    db 0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 66, 2, 8
    db OP_ADSR
    db 9, 224, 1, 0, 0, 0, 0, 128, 63, 0, 160, 227, 69, 76, 17, 0
    db 0, 0, 1
    db OP_MUL
    db 1
    db OP_MONO_OUT
    db 219, 52, 173, 62
    db OP_ACTIVE
    db 1, 1, 9
    db OP_END
; stack links: 1
patch_3:
    db OP_AUDIO_IN
    db 0, 0, 1
    db OP_DELAY_REVERB
    db OP_AUDIO_OUT
    db 2
    db OP_END
patches_end:

section .bss
normalized:
%ifdef USE_NORMALIZED
    resd patches_end - patches_data
%endif
lane_inputs: resd NUM_LANES * 2
voice_data: resd VOICE_WORDS
; Win32 cdecl. The caller supplies SONG_SAMPLES * 2 floats.
; All mutable player state belongs to this module. Calls must be serialized.
bits 32
%macro syn_read 3
%if %3 = 1
    movzx %1, byte [%2]
%elif %3 = 2
    movzx %1, word [%2]
%else
    mov %1, dword [%2]
%endif
%endmacro

section .bss
frame_input: resd 2
frame_output: resd 2
frame_active: resd 1
frame_gate: resd 1
frame_trigger: resd 1
frame_note: resd 1
frame_velocity: resd 1
section .text
global _synthen_render
_synthen_render:
    pushad
    sub esp, 108
    fnsave [esp]
    cld
    xor eax, eax
    mov edi, normalized
    mov ecx, syn_bss_end - normalized
    rep stosb
%ifdef USE_NORMALIZED
    ; Every byte has a signed, scaled mirror. Only normalized operands read it.
    xor ecx, ecx
.normalize:
    movsx eax, byte [patches_data + ecx]
    push eax
    fild dword [esp]
    pop eax
    fmul dword [syn_scale]
    fstp dword [normalized + ecx*4]
    inc ecx
    cmp ecx, patches_end - patches_data
    jb .normalize
%endif
%ifdef USE_RANDOM
    mov dword [vm_tmp+8], RANDOM_SEED
%ifdef RNG_BSS
    mov dword [vm_tmp+12], 0x38000000
%endif
%endif

    mov edi, [esp + 108 + 32 + 4]
    call seq_render
    frstor [esp]
    add esp, 108
    popad
    ret

%ifdef USE_SCALE
syn_scale: dd 0.0078125
%macro syn_normalized 1
%ifdef USE_NORMALIZED
    mov eax, esi
    sub eax, patches_data
    fld dword [normalized + eax*4 + %1*4]
%else
    movsx eax, byte [esi+%1]
    push eax
    fild dword [esp]
    pop eax
    fmul dword [syn_scale]
%endif
%endmacro
%endif

; EAX = section, EBX = voice. All offsets are known at export.
render_section:
    pushad
    imul ecx, eax, PATCH_BYTES + LANE_BYTES
    syn_read esi, sections + ecx, PATCH_BYTES
    add esi, patches_data
    syn_read edi, voice_bases + eax*BASE_BYTES, BASE_BYTES
%if MAX_VOICES > 1
    syn_read ecx, voice_strides + eax*STRIDE_BYTES, STRIDE_BYTES
    imul ecx, ebx
    add edi, ecx
%endif
    lea edi, [voice_data + edi*4]
%ifdef HAS_ARRAYS
%if ARRAY_BYTES
    syn_read ebp, array_bases + eax*ARRAY_BYTES, ARRAY_BYTES
    add ebp, array_layout
%else
    mov ebp, array_layout
%endif
%endif
    mov eax, [frame_gate]
    mov [frame_active], eax
    xor eax, eax
    mov [frame_output], eax
    mov [frame_output+4], eax
    call vm_run
    popad
    ret

%ifdef USE_RANDOM
; EBX = vm_tmp. The signed high word times 2^-15 is exact in f32.
random_float:
    imul eax, [ebx+8], 125
    inc eax
    mov [ebx+8], eax
    fild word [ebx+10]
    fmul dword [ebx+12]
    ret
%endif

; Unary helpers for generated node routines. Preserve ESI, EDI, EBP
; and all x87 values below ST0. The player runs with CW = 037fh.
section .bss
vm_spill: rest 1
alignb 4

section .text
vm_nearest: dw 0x037f
vm_down:    dw 0x077f
vm_trunc:   dw 0x0f7f

vm_round:
%ifndef EXTENDED_PRECISION
    fstp dword [ebx]
    fld dword [ebx]
%endif
    ret

; Truncate with saturation. Return an exact integer, including INT_MAX.
%ifdef USE_TO_INT
vm_to_int:
    fstp dword [ebx]
    mov ecx, [ebx]
    mov eax, ecx
    and eax, 0x7fffffff
    cmp eax, 0x7f800000
    ja .nan
    cmp eax, 0x4f000000
    jae .saturate
    fld dword [ebx]
    fldcw [vm_trunc]
    fistp dword [ebx]
    fldcw [vm_nearest]
    fild dword [ebx]
    ret
.nan:
    fldz
    ret
.saturate:
    sar ecx, 31
    xor ecx, 0x7fffffff
    mov [ebx], ecx
    fild dword [ebx]
    ret
%endif
%ifdef USE_FLOOR
vm_floor:
    fldcw [vm_down]
    frndint
    fldcw [vm_nearest]
    ret
%endif
%ifdef USE_AFRACT
vm_phase_scale: dd 4294967296.0
vm_afract:
    fmul dword [vm_phase_scale]
    fistp qword [ebx]           ; nearest even, invalid gives 80000000:00000000
    and dword [ebx+4], 0        ; zero-extend the wrapped low dword
    fild qword [ebx]
    fdiv dword [vm_phase_scale]
    jmp vm_round
%endif
%ifdef USE_FRACT
vm_fract:
    fst dword [ebx]
    fldcw [vm_down]
    frndint
    fldcw [vm_nearest]
    fsubr dword [ebx]
    jmp vm_round
%endif

; At depth eight, spill the adjacent operand without narrowing it.
; The normal entry points may use one free x87 register.
%macro vm_full 1
%1_full:
    fxch st1
    fstp tword [vm_spill]
    call %1
    fld tword [vm_spill]
    fxch st1
    ret
%endmacro

%ifdef USE_SIN
%ifdef FULL_SIN
vm_full vm_sin
%endif
vm_sin:
    fsin
    fnstsw ax
    test ah, 4
    jz vm_round
    ; FSIN leaves finite inputs of magnitude >= 2^63 unchanged.
    fldpi
    fadd st0, st0
    fxch st1
.reduce:
    fprem1
    fnstsw ax
    test ah, 4
    jnz .reduce
    fstp st1
    fsin
    jmp vm_round
%endif
%ifdef USE_EXP2
%ifdef FULL_EXP2
vm_full vm_exp2
%endif
vm_one: dd 1.0
vm_exp2:
    fst dword [ebx]
    mov eax, [ebx]
    cmp eax, 0xff800000
    je .negative_infinity
    cmp eax, 0x7f800000
    je vm_round
    fld st0
    frndint
    fxch st1
    fsub st0, st1
    f2xm1
    fadd dword [vm_one]
    fscale
    fstp st1
    jmp vm_round
.negative_infinity:
    fstp st0
    fldz
    ret
%endif


section .data
literal_0: dd 0x4f800000
literal_1: dd 0x43dc0000
literal_2: dd 0x42680000
literal_3: dd 0x41400000
literal_4: dd 0x37aec33e
literal_5: dd 0x30000000
literal_6: dd 0x30c90fdb
literal_7: dd 0xc2000000
literal_8: dd 0x3f7e0000
literal_9: dd 0x7fffffff
literal_10: dd 0x41800000
literal_11: dd 0xc1800000
literal_12: dd 0x3ed40000
literal_13: dd 0x40800000
literal_14: dd 0x40490fdb
literal_15: dd 0x3efae148
vm_tmp: dq 0
    dd 0, 0x38000000 ; RNG state and scale
literal_16: dd 0x41a00000
literal_17: dd 0x44d2a000
literal_18: dd 0x3fc90fdb
literal_19: dd 0x3f8aaaab
literal_20: dd 0x3f000000
literal_21: dd 0x40000000
literal_22: dd 0x3f0c0000
literal_23: dd 0x3ec00000
literal_24: dd 0x00001393
literal_25: dd 0x000017de
literal_26: dd 0x00001cf4
literal_27: dd 0x0000216b
literal_28: dd 0x0000bb80
literal_29: dd 0x00005dc0
literal_30: dd 0x00011940
literal_31: dd 0x3ea00000

section .text
node_table:
    dd node_end
    dd node_0
    dd node_1
    dd node_3
    dd node_4
    dd node_5
    dd node_6
    dd node_7
    dd node_10
    dd node_active
node_end:
    ret
vm_run:
    mov ebx, vm_tmp
vm_next:
    movzx eax, byte [esi]
    inc esi
    jmp [node_table + eax*4]
node_active:
    movzx ecx, byte [esi]
    inc esi
    inc ecx
    xor edx, edx
.collect:
    movzx eax, byte [esi]
    inc esi
    or edx, [edi + eax*4]
    loop .collect
    add edx, edx
    setnz cl
    mov [frame_active], ecx
    jmp vm_next

node_0:
    mov eax, [frame_gate]
    and eax, [frame_trigger]
    jz .at10
    syn_normalized 0
    call random_float
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    movzx ecx, byte [esi+1]
    fmul dword [ebx+literal_0-vm_tmp]
    fistp qword [ebx]
    mov eax, [ebx]
    mov [edi+ecx*4], eax
.at10:
    fld dword [ebx+literal_1-vm_tmp]
    fild dword [frame_note]
    fld dword [ebx+literal_2-vm_tmp]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [esi+2]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [esi+6]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [ebx+literal_3-vm_tmp]
    fdivp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [esi+10]
    add esi, 14
    lodsb
    cmp al, 1
    je tail_2
    cmp al, 2
    je tail_8
tail_0:
    call resume_0
exit_0:
    fistp dword [ebx]
    mov eax, [ebx]
    xor eax, 0x80000000
    mov [ebx], eax
    fild dword [ebx]
    fmul dword [ebx+literal_5-vm_tmp]
    fstp dword [ebx]
    fld dword [ebx]
    movzx ecx, word [esi+0]
    test ch, ch
    jnz .pass3
    fstp dword [edi+ecx*4]
.pass3:
    add esi, 2
    jmp vm_next
tail_2:
    call resume_0
exit_2:
    fmul dword [ebx+literal_6-vm_tmp]
    fstp dword [ebx]
    fld dword [ebx]
    fsin
    fstp dword [ebx]
    fld dword [ebx]
    jmp vm_next
tail_8:
    fld dword [ebx+literal_7-vm_tmp]
    fld dword [edi+0]
    fld dword [ebx+literal_8-vm_tmp]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fucomi st0, st0
    jp .left4
    fucomi st0, st1
    jp .right4
    ja .right4
.left4:
    fxch st1
.right4:
    fstp st1
    fucomi st0, st0
    jp .left5
    fucomi st0, st1
    jb .right5
.left5:
    fxch st1
.right5:
    fstp st1
    call resume_0
exit_8:
    fmul dword [ebx+literal_6-vm_tmp]
    fstp dword [ebx]
    fld dword [ebx]
    fsin
    fstp dword [ebx]
    fld dword [ebx]
    jmp vm_next
resume_0:
    movzx edx, byte [esi]
    lea edx, [edi+edx*4]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    call vm_exp2
    fmulp st1, st0
    fstp dword [edx+0]
    fld dword [edx+0]
    fld dword [ebx+literal_4-vm_tmp]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fmul dword [ebx+literal_0-vm_tmp]
    fistp qword [ebx]
    mov eax, [ebx]
    add [edx-4], eax
    fild dword [edx-4]
    add esi, 1
    ret

node_1:
    movzx edx, byte [esi]
    lea edx, [edi+edx*4]
    fldz
    fstp dword [edx+0]
    cmp byte [frame_trigger], 0
    je .at10
    fldz
    fistp dword [edx+12]
    fld dword [edx+4]
    fstp dword [edx+8]
    fldz
    fistp dword [edx+16]
.at10:
    fild dword [edx+12]
    fild dword [ebx+literal_9-vm_tmp]
    fucomip st0, st1
    fstp st0
    jbe .at18
    inc dword [edx+12]
.at18:
    cmp byte [frame_gate], 0
    je .at57
    fld1
    fstp dword [edx+0]
    fild dword [edx+16]
    fstp dword [ebx]
    shl dword [ebx], 1
    jnz .at45
    fild dword [esi+1]
    fistp dword [edx+20]
    fild dword [edx+12]
    fild dword [edx+20]
    fucomip st0, st1
    fstp st0
    ja .at38
    fld1
    fstp dword [edx+4]
    fld1
    fistp dword [edx+16]
    fldz
    fistp dword [edx+12]
    jmp .at44
.at38:
    fild dword [edx+12]
    fstp dword [ebx]
    fld dword [ebx]
    fild dword [edx+20]
    fstp dword [ebx]
    fld dword [ebx]
    fdivp st1, st0
    fstp dword [edx+4]
.at44:
    jmp .at56
.at45:
    fld1
    fld dword [esi+5]
    fld1
    fild dword [edx+12]
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [esi+9]
    fdivp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fucomi st0, st0
    jp .left52
    fucomi st0, st1
    jb .right52
.left52:
    fxch st1
.right52:
    fstp st1
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fsubp st1, st0
    fstp dword [edx+4]
.at56:
    jmp .at76
.at57:
    fild dword [esi+13]
    fistp dword [edx+20]
    fld dword [edx+8]
    fldz
    fild dword [edx+20]
    fild dword [edx+12]
    fsubp st1, st0
    fistp qword [ebx]
    fild dword [ebx]
    fucomi st0, st1
    ja .right64
.left64:
    fxch st1
.right64:
    fstp st1
    fstp dword [ebx]
    fld dword [ebx]
    fild dword [edx+20]
    fstp dword [ebx]
    fld dword [ebx]
    fdivp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fmulp st1, st0
    fstp dword [edx+4]
    fld dword [edx+4]
    fldz
    fxch st1
    fucomip st0, st1
    fstp st0
    seta al
    movzx eax, al
    mov [ebx], eax
    fild dword [ebx]
    fstp dword [edx+0]
.at76:
    fld dword [edx+4]
    fld dword [frame_velocity]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    movzx ecx, word [esi+17]
    test ch, ch
    jnz .pass79
    fstp dword [edi+ecx*4]
.pass79:
    add esi, 19
    jmp vm_next

node_3:
    lodsb
    cmp al, 1
    je tail_9
tail_3:
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+4]
    faddp st1, st0
    fstp dword [edi+60]
    fld dword [edi+60]
    fld dword [edi+0]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    jmp vm_next
tail_9:
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    jmp vm_next

node_4:
    fld dword [ebx+literal_10-vm_tmp]
    fld dword [ebx+literal_11-vm_tmp]
    fld dword [edi+8]
    fld dword [ebx+literal_12-vm_tmp]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [ebx+literal_13-vm_tmp]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fucomi st0, st0
    jp .left7
    fucomi st0, st1
    jp .right7
    ja .right7
.left7:
    fxch st1
.right7:
    fstp st1
    fucomi st0, st0
    jp .left8
    fucomi st0, st1
    jb .right8
.left8:
    fxch st1
.right8:
    fstp st1
    fstp dword [edi+96]
    fld dword [ebx+literal_14-vm_tmp]
    fld dword [ebx+literal_15-vm_tmp]
    fld dword [ebx+literal_16-vm_tmp]
    fld dword [ebx+literal_17-vm_tmp]
    fld dword [edi+96]
    call vm_exp2
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fucomi st0, st0
    jp .left17
    fucomi st0, st1
    jp .right17
    ja .right17
.left17:
    fxch st1
.right17:
    fstp st1
    fld dword [ebx+literal_4-vm_tmp]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fucomi st0, st0
    jp .left20
    fucomi st0, st1
    jb .right20
.left20:
    fxch st1
.right20:
    fstp st1
    fmulp st1, st0
    fstp dword [edi+96]
    fld dword [edi+96]
    call vm_sin
    fld dword [ebx+literal_18-vm_tmp]
    fld dword [edi+96]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    call vm_sin
    fdivp st1, st0
    fstp dword [edi+100]
    fld dword [ebx+literal_19-vm_tmp]
    fstp dword [edi+104]
    fld1
    fld dword [ebx+literal_16-vm_tmp]
    fld dword [ebx+literal_20-vm_tmp]
    fld dword [edi+104]
    call vm_exp2
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fucomi st0, st0
    jp .left39
    fucomi st0, st1
    jb .right39
.left39:
    fxch st1
.right39:
    fstp st1
    fdivp st1, st0
    fstp dword [edi+104]
    fld dword [edi+100]
    fld dword [edi+104]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+88]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+92]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld1
    fld dword [edi+100]
    fld dword [edi+100]
    fld dword [edi+104]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fdivp st1, st0
    fstp dword [edi+108]
    fld dword [edi+100]
    fld dword [edi+108]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+88]
    faddp st1, st0
    fstp dword [edi+112]
    fld dword [edi+100]
    fld dword [edi+112]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+92]
    faddp st1, st0
    fstp dword [edi+116]
    fld dword [ebx+literal_21-vm_tmp]
    fld dword [edi+112]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+88]
    fsubp st1, st0
    fstp dword [edi+88]
    fld dword [ebx+literal_21-vm_tmp]
    fld dword [edi+116]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+92]
    fsubp st1, st0
    fstp dword [edi+92]
    fld dword [edi+116]
    jmp vm_next

node_5:
    fld dword [esi+0]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld st0
    fadd dword [frame_output]
    fstp dword [frame_output]
    fadd dword [frame_output+4]
    fstp dword [frame_output+4]
    add esi, 4
    jmp vm_next

node_6:
    fld dword [frame_input]
    movzx ecx, word [esi+0]
    test ch, ch
    jnz .pass1
    fstp dword [edi+ecx*4]
.pass1:
    fld dword [frame_input+4]
    movzx ecx, byte [esi+2]
    fstp dword [edi+ecx*4]
    add esi, 3
    jmp vm_next

node_7:
    fadd dword [frame_output]
    fstp dword [frame_output]
    movzx ecx, byte [esi+0]
    fld dword [edi+ecx*4]
    fadd dword [frame_output+4]
    fstp dword [frame_output+4]
    add esi, 1
    jmp vm_next

node_10:
    fld dword [ebx+literal_22-vm_tmp]
    fstp dword [edi+72]
    fld dword [ebx+literal_23-vm_tmp]
    fstp dword [edi+76]
    fild dword [edi+12]
    fild dword [ebx+literal_24-vm_tmp]
    fucomip st0, st1
    fstp st0
    ja .at10
    fldz
    fistp dword [edi+12]
.at10:
    fild dword [edi+16]
    fild dword [ebx+literal_25-vm_tmp]
    fucomip st0, st1
    fstp st0
    ja .at16
    fldz
    fistp dword [edi+16]
.at16:
    fild dword [edi+20]
    fild dword [ebx+literal_26-vm_tmp]
    fucomip st0, st1
    fstp st0
    ja .at22
    fldz
    fistp dword [edi+20]
.at22:
    fild dword [edi+24]
    fild dword [ebx+literal_27-vm_tmp]
    fucomip st0, st1
    fstp st0
    ja .at28
    fldz
    fistp dword [edi+24]
.at28:
    fild dword [edi+12]
    fistp dword [ebx]
    mov eax, [ebx]
    cmp eax, 96000
    jae .miss29
    fld dword [edi+eax*4+80]
    jmp .read29
.miss29:
    fldz
.read29:
    fstp dword [edi+28]
    fild dword [ebx+literal_28-vm_tmp]
    fild dword [edi+16]
    faddp st1, st0
    fistp qword [ebx]
    fild dword [ebx]
    fistp dword [ebx]
    mov eax, [ebx]
    cmp eax, 96000
    jae .miss34
    fld dword [edi+eax*4+80]
    jmp .read34
.miss34:
    fldz
.read34:
    fstp dword [edi+32]
    fild dword [ebx+literal_29-vm_tmp]
    fild dword [edi+20]
    faddp st1, st0
    fistp qword [ebx]
    fild dword [ebx]
    fistp dword [ebx]
    mov eax, [ebx]
    cmp eax, 96000
    jae .miss39
    fld dword [edi+eax*4+80]
    jmp .read39
.miss39:
    fldz
.read39:
    fstp dword [edi+36]
    fild dword [ebx+literal_30-vm_tmp]
    fild dword [edi+24]
    faddp st1, st0
    fistp qword [ebx]
    fild dword [ebx]
    fistp dword [ebx]
    mov eax, [ebx]
    cmp eax, 96000
    jae .miss44
    fld dword [edi+eax*4+80]
    jmp .read44
.miss44:
    fldz
.read44:
    fstp dword [edi+40]
    fld dword [edi+28]
    fld dword [edi+72]
    fld dword [edi+44]
    fld dword [edi+28]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    faddp st1, st0
    fstp dword [edi+44]
    fld dword [edi+32]
    fld dword [edi+72]
    fld dword [edi+48]
    fld dword [edi+32]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    faddp st1, st0
    fstp dword [edi+48]
    fld dword [edi+36]
    fld dword [edi+72]
    fld dword [edi+52]
    fld dword [edi+36]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    faddp st1, st0
    fstp dword [edi+52]
    fld dword [edi+40]
    fld dword [edi+72]
    fld dword [edi+56]
    fld dword [edi+40]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    faddp st1, st0
    fstp dword [edi+56]
    fld dword [ebx+literal_31-vm_tmp]
    fstp dword [edi+68]
    fild dword [edi+12]
    fld dword [edi+0]
    fld dword [edi+68]
    fld dword [edi+44]
    fld dword [edi+48]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+52]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+56]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    faddp st1, st0
    fxch st1
    fistp dword [ebx]
    mov eax, [ebx]
    cmp eax, 96000
    jae .miss92
    fst dword [edi+eax*4+80]
.miss92:
    fstp st0
    fild dword [ebx+literal_28-vm_tmp]
    fild dword [edi+16]
    faddp st1, st0
    fistp qword [ebx]
    fild dword [ebx]
    fld dword [edi+4]
    fld dword [edi+68]
    fld dword [edi+44]
    fld dword [edi+48]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+52]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+56]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    faddp st1, st0
    fxch st1
    fistp dword [ebx]
    mov eax, [ebx]
    cmp eax, 96000
    jae .miss107
    fst dword [edi+eax*4+80]
.miss107:
    fstp st0
    fild dword [ebx+literal_29-vm_tmp]
    fild dword [edi+20]
    faddp st1, st0
    fistp qword [ebx]
    fild dword [ebx]
    fld dword [edi+0]
    fld dword [edi+68]
    fld dword [edi+44]
    fld dword [edi+48]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+52]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+56]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    faddp st1, st0
    fxch st1
    fistp dword [ebx]
    mov eax, [ebx]
    cmp eax, 96000
    jae .miss122
    fst dword [edi+eax*4+80]
.miss122:
    fstp st0
    fild dword [ebx+literal_30-vm_tmp]
    fild dword [edi+24]
    faddp st1, st0
    fistp qword [ebx]
    fild dword [ebx]
    fld dword [edi+4]
    fld dword [edi+68]
    fld dword [edi+44]
    fld dword [edi+48]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+52]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+56]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    faddp st1, st0
    fxch st1
    fistp dword [ebx]
    mov eax, [ebx]
    cmp eax, 96000
    jae .miss137
    fst dword [edi+eax*4+80]
.miss137:
    fstp st0
    inc dword [edi+12]
    inc dword [edi+16]
    inc dword [edi+20]
    inc dword [edi+24]
    fld dword [edi+28]
    fld dword [edi+36]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [ebx+literal_20-vm_tmp]
    fmulp st1, st0
    fstp dword [edi+60]
    fld dword [edi+32]
    fld dword [edi+40]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [ebx+literal_20-vm_tmp]
    fmulp st1, st0
    fstp dword [edi+64]
    fld1
    fld dword [edi+76]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+0]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+76]
    fld dword [edi+60]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld1
    fld dword [edi+76]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+4]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edi+76]
    fld dword [edi+64]
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    faddp st1, st0
    fstp dword [edi+8]
    jmp vm_next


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
seq_send:
%if NUM_LANES > 1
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
    cmp dl, 121
    jne .note_on
    cmp byte [ecx + 1], 0
    je .next_track
    mov word [ecx + 1], 0x0100
    jmp .next_track
.note_on:
%else
    xor ecx, ecx
    xchg ecx, [seq_held + eax*4]
    test ecx, ecx
    jz .released
    mov word [ecx + 1], 0x0100           ; gate off, trigger on
.released:
    cmp dl, 121
    je .next_track                       ; OFF never advances round robin
%if MAX_VOICES > 1
    mov ecx, [seq_next + eax*4]
    push ecx
    inc ecx
    cmp ecx, MAX_VOICES
    jb .allocated
    xor ecx, ecx
.allocated:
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
    mov ecx, NUM_LANES * 2
    rep stosd
    pop edi
%if NUM_TRACKS
%ifdef TRACK_AUDIO_IN
    mov [frame_input], eax
    mov [frame_input + 4], eax
%endif
    mov esi, seq_voices
.track:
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
%ifdef USE_NOTE
    mov [frame_note], ebx
%endif
%ifdef USE_TRIGGER
    mov [frame_trigger], ebx
%endif
    mov dword [frame_gate], 1
%if NUM_FULL_PATTERNS
    mov dword [frame_velocity], 0x3f800000
%endif
.lane:
%ifdef HAS_GLOBALS
    call render_globals
%endif
    mov ecx, [lane_inputs + eax*8 - NUM_TRACKS*8]
    mov [frame_input], ecx
    mov ecx, [lane_inputs + eax*8 - NUM_TRACKS*8 + 4]
    mov [frame_input + 4], ecx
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
    dec SEQ_LEFT
    jnz .sample
    inc dword [seq_row]
    cmp dword [seq_row], SONG_ROWS
    jb .row
    ret

section .bss
syn_bss_end:
