; Standalone Win32 waveOut alternative, linked after the generated song.
bits 32
%ifdef SEPARATE_PLAYER
extern _synthen_render
%endif
extern _Sleep@4, _ExitProcess@4
extern _waveOutOpen@24, _waveOutPrepareHeader@12, _waveOutWrite@12
extern _waveOutUnprepareHeader@12, _waveOutClose@4
global _play_start

%if SONG_SAMPLES <= 0 || SONG_SAMPLES > 0x0fffffff
    %error Invalid Win32 playback buffer length
%endif

section .bss
play_audio: resd SONG_SAMPLES * 2

section .data
play_header:
    dd play_audio, SONG_SAMPLES * 8, 0, 0
play_flags:
    dd 0, 0, 0, 0
play_header_size equ $ - play_header
play_format:
    dw 3, 2                       ; WAVE_FORMAT_IEEE_FLOAT, stereo
    dd SAMPLE_RATE, SAMPLE_RATE * 8
    dw 8, 32, 0

; ESI holds the WAVEHDR and EDI the HWAVEOUT across stdcall functions.
%macro play_call 1
    push play_header_size
    push esi
    push edi
    call %1
%endmacro

section .text
_play_start:
    mov esi, play_header
    push dword [esi]
    call _synthen_render
    ; Reuse the cdecl argument slot as the HWAVEOUT output parameter.
    mov ecx, esp
    xor ebx, ebx
    push ebx                      ; CALLBACK_NULL
    push ebx
    push ebx
    push play_format
    push -1                       ; WAVE_MAPPER
    push ecx
    call _waveOutOpen@24
    pop edi
    or ebx, eax
    jnz .exit
    play_call _waveOutPrepareHeader@12
    or ebx, eax
    jnz .close
    play_call _waveOutWrite@12
    or ebx, eax
    jnz .unprepare
.wait:
    push 10
    call _Sleep@4
    test byte [esi + play_flags - play_header], 1  ; WHDR_DONE
    jz .wait
.unprepare:
    play_call _waveOutUnprepareHeader@12
    or ebx, eax
.close:
    push edi
    call _waveOutClose@4
    or ebx, eax
.exit:
    push ebx
    call _ExitProcess@4
