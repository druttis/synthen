; Standalone Win32 host. NASM pre-includes the exported song with -p.
bits 32
%ifdef SEPARATE_PLAYER
extern _synthen_render
%endif
extern _CreateEventA@16, _WaitForSingleObject@8, _CloseHandle@4, _ExitProcess@4
extern _waveOutOpen@24, _waveOutPrepareHeader@12, _waveOutWrite@12
extern _waveOutUnprepareHeader@12, _waveOutClose@4, _waveOutReset@4
global _play_start

%if SONG_SAMPLES <= 0 || SONG_SAMPLES > 0x0fffffff
    %error Invalid Win32 playback buffer length
%endif

section .bss
play_event: resd 1
play_device: resd 1
play_audio: resd SONG_SAMPLES * 2

section .data
play_format:
    dw 3, 2                       ; WAVE_FORMAT_IEEE_FLOAT, stereo
    dd SAMPLE_RATE, SAMPLE_RATE * 8
    dw 8, 32, 0
align 4
play_header:
    dd play_audio, SONG_SAMPLES * 8, 0, 0
play_flags:
    dd 0, 0, 0, 0
play_header_size equ $ - play_header

section .text
_play_start:
    push play_audio
    call _synthen_render
    add esp, 4

    mov ebx, 1
    push 0
    push 0
    push 0                         ; auto-reset
    push 0
    call _CreateEventA@16
    test eax, eax
    jz .exit
    mov [play_event], eax
    push 0x50000                   ; CALLBACK_EVENT
    push 0
    push eax
    push play_format
    push -1                        ; WAVE_MAPPER
    push play_device
    call _waveOutOpen@24
    test eax, eax
    jnz .close_event
    push play_header_size
    push play_header
    push dword [play_device]
    call _waveOutPrepareHeader@12
    test eax, eax
    jnz .close_device
    push play_header_size
    push play_header
    push dword [play_device]
    call _waveOutWrite@12
    test eax, eax
    jnz .unprepare
.wait:
    ; The device can also signal on open. Only WHDR_DONE means playback ended.
    test byte [play_flags], 1
    jnz .done
    push -1
    push dword [play_event]
    call _WaitForSingleObject@8
    test eax, eax
    jz .wait
    push dword [play_device]
    call _waveOutReset@4
    jmp .unprepare
.done:
    xor ebx, ebx
.unprepare:
    push play_header_size
    push play_header
    push dword [play_device]
    call _waveOutUnprepareHeader@12
    or ebx, eax
.close_device:
    push dword [play_device]
    call _waveOutClose@4
    or ebx, eax
.close_event:
    push dword [play_event]
    call _CloseHandle@4
.exit:
    push ebx
    call _ExitProcess@4
