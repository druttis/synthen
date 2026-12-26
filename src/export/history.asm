; Slot zero is permanently silent. Each other slot belongs to a single
; source, even if several sections or nodes read it.
section .bss
history: resq HISTORY_SLOTS
%ifdef LAST_VOICE
last_voice: resd 1
%endif
%ifdef LAST_TRACK
last_track: resd 1
%endif
%ifdef LAST_FX
last_fx: resd 1
%endif

section .text
; ESI = raw stereo source, ECX = history slot. Keep ordinary sends intact.
history_store:
    test ecx, ecx
    jz .done
    pushad
    lea edi, [history + ecx*8]
    mov ecx, 2
.channel:
    lodsd
    mov edx, eax
    and edx, 0x7fffffff
    cmp edx, 0x3f800000
    jbe .save
    and eax, 0x80000000
    or eax, 0x3f800000
    cmp edx, 0x7f800000
    jb .save
    xor eax, eax
.save:
    stosd
    loop .channel
    popad
.done:
    ret

; EAX = section, before globals. Each FX lane has a single local instance,
; which reads its own lane slot for Last Voice.
%macro hist_section 0
%ifdef LAST_VOICE
    syn_read ecx, voice_slots + eax*SLOT_BYTES, SLOT_BYTES
    mov [last_voice], ecx
%endif
%ifdef LAST_TRACK
    syn_read ecx, track_slots + eax*SLOT_BYTES, SLOT_BYTES
    mov [last_track], ecx
%endif
%ifdef LAST_FX
    syn_read ecx, fx_slots + eax*SLOT_BYTES, SLOT_BYTES
    mov [last_fx], ecx
%endif
%endmacro

; ESI = active track slot, EBX = voice. Only note-on resets its history.
%macro hist_voice 0
%ifdef LAST_VOICE
    syn_read ecx, voice_slots + eax*SLOT_BYTES, SLOT_BYTES
    test ecx, ecx
    jz %%done
    add ecx, ebx
    mov [last_voice], ecx
    cmp word [esi + 1], 0x0101
    jne %%done
    xor edx, edx
    mov [history + ecx*8], edx
    mov [history + ecx*8 + 4], edx
%%done:
%endif
%endmacro

%macro hist_save_voice 0
%ifdef LAST_VOICE
    push esi
    mov esi, frame_output
    mov ecx, [last_voice]
    call history_store
    pop esi
%endif
%endmacro

%macro hist_save_track 0
%ifdef LAST_TRACK
    mov ecx, [last_track]
    call history_store
%endif
%endmacro

; The current lane's input has already been consumed. Reuse it for staging
; so later lanes see the same frozen returns as earlier lanes and tracks.
%macro hist_stage_lane 0
%if HISTORY_LANES
    mov ecx, [frame_output]
    mov [lane_inputs + eax*8 - NUM_TRACKS*8], ecx
    mov ecx, [frame_output + 4]
    mov [lane_inputs + eax*8 - NUM_TRACKS*8 + 4], ecx
%endif
%endmacro

%macro hist_publish 0
%if HISTORY_LANES
    mov ecx, HISTORY_LANES
%%lane:
    syn_read esi, history_lanes + ecx*LANE_BYTES - LANE_BYTES, LANE_BYTES
    lea esi, [lane_inputs + esi*8]
    call history_store
    loop %%lane
%endif
%endmacro
