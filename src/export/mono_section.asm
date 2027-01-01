%ifdef MONO_SAMPLE
    ; ESI selects a track or the extra master record. MOVZX keeps CH
    ; zero until the trigger has been consumed and clears the high bytes.
    movzx ecx, byte [esi+1]
    mov [ebx+frame_gate-frame_input], ecx
    mov [ebx+frame_active-frame_input], ecx
%ifdef USE_TRIGGER
    mov cl, [esi+2]
    mov [esi+2], ch
    mov [ebx+frame_trigger-frame_input], ecx
%endif
%ifdef USE_NOTE
    mov cl, [esi+3]
    mov [ebx+frame_note-frame_input], ecx
%endif
%endif
    syn_read esi, sections + eax*PATCH_BYTES, PATCH_BYTES
    add esi, patches_data
%ifdef MONO_SECTION
    imul edi, eax, MONO_STRIDE*4
    add edi, voice_data
%else
    imul edi, eax, MONO_STRIDE
    lea edi, [voice_data + edi*4]
%endif
%ifdef HAS_ARRAYS
%if ARRAY_BYTES
    syn_read ebp, array_bases + eax*ARRAY_BYTES, ARRAY_BYTES
    add ebp, array_layout
%else
    mov ebp, array_layout
%endif
%endif
%ifndef MONO_SAMPLE
    mov eax, [ebx+frame_gate-frame_input]
    mov [ebx+frame_active-frame_input], eax
%endif
%ifdef MONO_CLEAR
    ; The section starts with an empty x87 stack. +0.0 as a double
    ; clears both contiguous binary32 output channels.
    fldz
    fstp qword [ebx+frame_output-frame_input]
%else
    xor eax, eax
    mov [ebx+frame_output-frame_input], eax
    mov [ebx+frame_output+4-frame_input], eax
%endif
