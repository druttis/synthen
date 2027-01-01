    cmp eax, VALUE_TRACKS
    jae .note_event
    ; A non-empty Value cell replaces both flags and the held value.
    ; Reset closes the gate without triggering, unlike Note OFF.
    cmp dl, 255
    jne .value_set
    xor edx, edx
    mov [esi], edx
    mov [esi + 4], edx
    jmp .next_track
.value_set:
    mov dword [esi], 0x010100
%ifdef USE_VELOCITY
    dec edx
    push edx
    fild dword [esp]
    mov dword [esp], 128
    fidiv dword [esp]
    pop edx
    fstp dword [esi + 4]
%endif
    jmp .next_track
.note_event:
