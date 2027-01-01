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
; FRAME_BEGIN
frame_input: resd 2
frame_output: resd 2
frame_active: resd 1
frame_gate: resd 1
frame_trigger: resd 1
frame_note: resd 1
frame_velocity: resd 1
; FRAME_END
section .text
global _synthen_render
_synthen_render:
    pushad
    sub esp, 108
    fnsave [esp]
%ifdef EXTENDED_PRECISION
    fldcw [vm_down]
%endif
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
%elifdef USE_NTABLE
    ; Index by the raw operand byte, but decode its signed value.
    xor ecx, ecx
.normalize:
    movsx eax, cl
    push eax
    fild dword [esp]
    pop eax
    fmul dword [syn_scale]
    fstp dword [normalized + ecx*4]
    inc cl
    jnz .normalize
%endif
%ifdef USE_RANDOM
    mov dword [vm_tmp+8], RANDOM_SEED
%ifdef RNG_BSS
    mov dword [vm_tmp+12], 0x38000000
%endif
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
%elifdef USE_NTABLE
    movzx eax, byte [esi+%1]
    fld dword [normalized + eax*4]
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
%ifdef MONO_STRIDE
    syn_read esi, sections + eax*PATCH_BYTES, PATCH_BYTES
    add esi, patches_data
    imul edi, eax, MONO_STRIDE
%else
    imul ecx, eax, PATCH_BYTES + LANE_BYTES
    syn_read esi, sections + ecx, PATCH_BYTES
    add esi, patches_data
    syn_read edi, voice_bases + eax*BASE_BYTES, BASE_BYTES
%if MAX_VOICES > 1
    syn_read ecx, voice_strides + eax*STRIDE_BYTES, STRIDE_BYTES
    imul ecx, ebx
    add edi, ecx
%endif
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
%ifdef MONO_STRIDE
    ; Single voice. EBX points at frame_input on entry.
    mov eax, [ebx+frame_gate-frame_input]
    mov [ebx+frame_active-frame_input], eax
    xor eax, eax
    mov [ebx+frame_output-frame_input], eax
    mov [ebx+frame_output+4-frame_input], eax
%else
    mov eax, [frame_gate]
    mov [frame_active], eax
    xor eax, eax
    mov [frame_output], eax
    mov [frame_output+4], eax
%endif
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
