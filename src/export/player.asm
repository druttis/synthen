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
    mov eax, RANDOM_SEED
    xor edx, edx
    call syn_mix64
    mov [syn_rng], eax
    mov [syn_rng+4], edx
%endif
; INITIAL_VALUES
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
section .bss
syn_rng: resd 2
section .text
; Same 64-bit state transition as src/random.rs, modulo 2^64.
%macro syn_mix_step 3
    mov ebx, eax
    mov ecx, edx
    shrd ebx, ecx, %1
    shr ecx, %1
    xor eax, ebx
    xor edx, ecx
    imul ecx, eax, %3
    imul edx, edx, %2
    add ecx, edx
    mov ebx, %2
    mul ebx
    add edx, ecx
%endmacro
syn_mix64:
    syn_mix_step 30, 0x1ce4e5b9, 0xbf58476d
    syn_mix_step 27, 0x133111eb, 0x94d049bb
    mov ebx, eax
    mov ecx, edx
    shrd ebx, ecx, 31
    shr ecx, 31
    xor eax, ebx
    xor edx, ecx
    ret

random_float:
    pushad
    add dword [syn_rng], 0x7f4a7c15
    adc dword [syn_rng+4], 0x9e3779b9
    mov eax, [syn_rng]
    mov edx, [syn_rng+4]
    call syn_mix64
    shr edx, 8
    push edx
    fild dword [esp]
    pop edx
    fmul dword [syn_rng_scale]
    popad
    ret
syn_rng_scale: dd 0x33800000
%endif
