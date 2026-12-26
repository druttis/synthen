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

; Layout of one decoded section, also used by vm_run.
struc syn_layout
    .types: resd 1
    .arrays: resd 1
    .base: resd 1
    .stride: resd 1
    .code: resd 1
    .active: resd 1
    .count: resd 1
endstruc

section .bss
frame_input: resd 2
frame_output: resd 2
frame_active: resd 1
frame_gate: resd 1
frame_trigger: resd 1
frame_note: resd 1
frame_velocity: resd 1
syn_layouts: resb syn_layout_size * (NUM_TRACKS + NUM_LANES)
syn_arrays: resd ARRAY_DESCRIPTORS * 3
syn_types: resb SCALAR_TYPES
alignb 4
syn_scalars: resd 1
syn_bindings: resd 1
syn_type_map: resd 1
syn_init_map: resd 1
syn_next_type: resd 1
syn_next_array: resd 1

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
%ifdef OP_PUSH
    ; Every byte has a signed, scaled mirror. Only PUSH reads it.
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
%ifdef OP_RANDOM
    mov eax, RANDOM_SEED
    xor edx, edx
    call syn_mix64
    mov [syn_rng], eax
    mov [syn_rng+4], edx
%endif
    call syn_init
    mov edi, [esp + 108 + 32 + 4]
    call seq_render
    frstor [esp]
    add esp, 108
    popad
    ret

%ifdef OP_PUSH
syn_scale: dd 0.0078125
%endif

; Read an unsigned LEB128 from ESI into EAX.
syn_uleb:
    xor eax, eax
    xor ecx, ecx
.more:
    movzx edx, byte [esi]
    inc esi
    and edx, 127
    shl edx, cl
    or eax, edx
    add ecx, 7
    test byte [esi-1], 128
    jnz .more
    ret

; Decode compact metadata once. Store word offsets for arrays and byte
; strides for voices. EDI follows voice_data in the emitted section order.
syn_init:
    mov dword [syn_next_type], syn_types
    mov dword [syn_next_array], syn_arrays
    mov ebp, syn_layouts
    mov edi, voice_data
    xor ebx, ebx
.section:
    push ebx
    mov [ebp + syn_layout.base], edi
    imul eax, ebx, PATCH_BYTES + LANE_BYTES
    syn_read edx, sections + eax, PATCH_BYTES
    add edx, patches_data
    mov [ebp + syn_layout.code], edx
    syn_read esi, section_metadata + ebx * META_BYTES, META_BYTES
    add esi, patch_metadata
    call syn_uleb
    mov [syn_scalars], eax
    mov ebx, eax
    call syn_uleb
    add eax, ebx
    mov [syn_bindings], eax
    call syn_uleb
    mov [ebp + syn_layout.count], eax
    mov eax, [syn_next_type]
    mov [ebp + syn_layout.types], eax
    add [syn_next_type], ebx
    mov eax, [syn_next_array]
    mov [ebp + syn_layout.arrays], eax
    ; Decode lengths and compute contiguous offsets after scalar memory.
    mov [ebp + syn_layout.stride], ebx
.lengths:
    cmp ebx, [syn_bindings]
    je .maps
    call syn_uleb
    mov edx, [syn_next_array]
    mov ecx, [ebp + syn_layout.stride]
    mov [edx], ecx
    mov [edx+4], eax
    add [ebp + syn_layout.stride], eax
    add dword [syn_next_array], 12
    inc ebx
    jmp .lengths
.maps:
    lea ecx, [ebx+7]
    shr ecx, 3
    mov [syn_type_map], esi
    add esi, ecx
    mov [syn_init_map], esi
    add esi, ecx
    xor ebx, ebx
    mov edx, [ebp + syn_layout.arrays]
.binding:
    cmp ebx, [syn_bindings]
    je .copy
    mov eax, [syn_type_map]
    bt [eax], ebx
    setc al
    cmp ebx, [syn_scalars]
    jae .array
    mov ecx, [ebp + syn_layout.types]
    mov [ecx+ebx], al
    mov ecx, 1
    jmp .value
.array:
    mov [edx+8], al
    mov ecx, [edx+4]
    add edx, 12
.value:
    mov eax, [syn_init_map]
    bt [eax], ebx
    jnc .zero
    lodsd
    rep stosd
.zero:
    lea edi, [edi+ecx*4]
    inc ebx
    jmp .binding
.copy:
    mov [ebp + syn_layout.active], esi
    pop ebx
    mov ecx, [ebp + syn_layout.stride]
    shl dword [ebp + syn_layout.stride], 2
    cmp ebx, NUM_TRACKS
    jae .next
%if MAX_VOICES > 1
    ; Forward copy repeats the first initialized voice into all its peers.
    mov esi, [ebp + syn_layout.base]
    imul ecx, MAX_VOICES - 1
    rep movsd
%endif
.next:
    add ebp, syn_layout_size
    inc ebx
    cmp ebx, NUM_TRACKS + NUM_LANES
    jb .section
    ret

; EAX = section, EBX = voice. Keep the sequencer's registers intact.
render_section:
    pushad
    imul ebp, eax, syn_layout_size
    add ebp, syn_layouts
    mov edi, [ebp + syn_layout.stride]
    imul edi, ebx
    add edi, [ebp + syn_layout.base]
    mov esi, [ebp + syn_layout.code]
    xor eax, eax
    mov [frame_output], eax
    mov [frame_output+4], eax
    push edi
    push ebp
    call vm_run
    pop ebp
    pop edi
    mov eax, [frame_gate]
    mov ecx, [ebp + syn_layout.count]
    test ecx, ecx
    jz .done
    mov esi, [ebp + syn_layout.active]
    xor eax, eax
.active:
    movzx edx, byte [esi]
    inc esi
    test dword [edi+edx*4], 0x7fffffff
    jnz .yes
    loop .active
    jmp .done
.yes:
    inc eax
.done:
    mov [frame_active], eax
    popad
    ret

%ifdef OP_RANDOM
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
