    cmp eax, VALUE_TRACKS
    jae .note_track
    ; Always run slot zero, even before the first event and after reset.
    movzx ecx, byte [esi + 1]
    mov [frame_gate], ecx
    hist_voice
%ifdef USE_TRIGGER
    movzx ecx, byte [esi + 2]
    mov [frame_trigger], ecx
    mov byte [esi + 2], 0
%endif
%ifdef USE_VELOCITY
    mov ecx, [esi + 4]
    mov [frame_velocity], ecx
%endif
    call render_section
    hist_save_voice
%ifdef USE_VELOCITY
%if !NUM_FULL_PATTERNS
    mov dword [frame_velocity], 0x3f800000
%endif
%endif
    add esi, MAX_VOICES * SEQ_SLOT
    jmp .next_section
.note_track:
