; SPEC.md §7 – Win32-spelare med x87
; Append after the generated song. Emit one raw stereo f32 stream on stdout.
bits 32
extern _GetStdHandle@4, _WriteFile@20, _ExitProcess@4
global _test_start

section .bss
; SPEC.md §22.1 – Reproducerbar tidmätning och profilering
; Time just the first checked call. Leave the repeatability check untimed.
%ifdef TIME_RENDER
%define BENCH_RUNS 1
%endif
%ifdef BENCH_RUNS
; SPEC.md §14 – DSP-patternmatchning och automatisk outlining
; Optional header before the audio: frequency and N+1 counter readings.
extern _QueryPerformanceFrequency@4, _QueryPerformanceCounter@4
bench_hz: resq 1
bench_ticks: resq BENCH_RUNS + 1
%endif
test_guard0: resd 1
test_a: resd SONG_SAMPLES * 2
test_guard1: resd 1
%ifndef SINGLE_RENDER
test_b: resd SONG_SAMPLES * 2
test_guard2: resd 1
%endif
test_written: resd 1
test_cw: resw 1

section .text
_test_start:
    cld
    ; Different fill patterns expose unwritten samples.
    mov edi, test_a
    mov eax, 0x7fc00001
    mov ecx, SONG_SAMPLES * 2
    rep stosd
%ifndef SINGLE_RENDER
    mov edi, test_b
    inc eax
    mov ecx, SONG_SAMPLES * 2
    rep stosd
    mov dword [test_guard2], 789
%endif
    mov dword [test_guard0], 123
    mov dword [test_guard1], 456
    fninit
    mov word [test_cw], 0x077f
    fldcw [test_cw]
    fld1
    mov ebx, 17
    mov ebp, 18
    mov esi, 19
    mov edi, 20
%macro check_render 1
%ifdef TIME_RENDER
%ifidn %1,test_a
    push bench_hz
    call _QueryPerformanceFrequency@4
    test eax, eax
    jz .failed
    push bench_ticks
    call _QueryPerformanceCounter@4
    test eax, eax
    jz .failed
%endif
%endif
    push dword %1
    call _synthen_render
    add esp, 4
%ifdef TIME_RENDER
%ifidn %1,test_a
    push bench_ticks + 8
    call _QueryPerformanceCounter@4
    test eax, eax
    jz .failed
%endif
%endif
    cmp ebx, 17
    jne .abi
    cmp ebp, 18
    jne .abi
    cmp esi, 19
    jne .abi
    cmp edi, 20
    jne .abi
    fnstcw [test_cw]
    cmp word [test_cw], 0x077f
    jne .abi
    fst dword [test_written]
    cmp dword [test_written], 0x3f800000
    jne .abi
    cmp dword [test_guard0], 123
    jne .bounds
    cmp dword [test_guard1], 456
    jne .bounds
%ifndef SINGLE_RENDER
    cmp dword [test_guard2], 789
    jne .bounds
%endif
%endmacro
    check_render test_a
%ifndef SINGLE_RENDER
    check_render test_b
    mov esi, test_a
    mov edi, test_b
    mov ecx, SONG_SAMPLES * 2
    repe cmpsd
    jne .mismatch
%endif
%ifdef BENCH_RUNS
%ifndef TIME_RENDER
    ; The two checked renders above warm up the same code and buffers.
    push bench_hz
    call _QueryPerformanceFrequency@4
    test eax, eax
    jz .failed
    mov esi, bench_ticks
.measure:
    push esi
    call _QueryPerformanceCounter@4
    test eax, eax
    jz .failed
    cmp esi, bench_ticks + BENCH_RUNS * 8
    je .measured
    add esi, 8
    push test_a
    call _synthen_render
    add esp, 4
    jmp .measure
.measured:
%endif
%endif
    push dword -11
    call _GetStdHandle@4
    mov ebx, eax
%ifdef BENCH_RUNS
    push dword 0
    push test_written
    push dword (BENCH_RUNS + 2) * 8
    push bench_hz
    push ebx
    call _WriteFile@20
    test eax, eax
    jz .failed
    cmp dword [test_written], (BENCH_RUNS + 2) * 8
    jne .failed
%ifdef PROFILE_STORES
    push dword 0
    push test_written
    push dword PROFILE_STORES
    push store_hits
    push ebx
    call _WriteFile@20
    test eax, eax
    jz .failed
    cmp dword [test_written], PROFILE_STORES
    jne .failed
%endif
%endif
    mov esi, test_a
    mov edi, SONG_SAMPLES * 8
.write:
    push dword 0
    push dword test_written
    push edi
    push esi
    push ebx
    call _WriteFile@20
    test eax, eax
    jz .failed
    mov eax, [test_written]
    test eax, eax
    jz .failed
    add esi, eax
    sub edi, eax
    jnz .write
    push dword 0
    call _ExitProcess@4
.abi:
    push dword 10
    call _ExitProcess@4
.bounds:
    push dword 11
    call _ExitProcess@4
.mismatch:
    push dword 12
    call _ExitProcess@4
.failed:
    push dword 13
    call _ExitProcess@4
