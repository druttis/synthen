; Unary helpers for generated node routines. Preserve ESI, EDI, EBP
; and all x87 values below ST0. Extended runs with CW = 077fh.
section .bss
vm_spill: rest 1
alignb 4

section .text
%ifdef USE_TO_INT
%define USE_TRUNC_CW 1
%endif
%ifdef USE_TRUNC_CW
vm_trunc:   dw 0x0f7f
%endif
%ifdef EXTENDED_PRECISION
vm_down: dw 0x077f
%ifdef USE_NEAREST
vm_nearest: dw 0x037f
%endif
%else
%ifdef USE_FLOOR
vm_down:    dw 0x077f
%endif
%ifdef USE_TRUNC_CW
%define USE_CW 1
%elifdef USE_FLOOR
%define USE_CW 1
%endif
%ifdef USE_CW
vm_nearest: dw 0x037f
%endif

%endif
vm_round:
; ROUND_RESULT
    ret

%ifdef USE_TRUTH
vm_truth:
    fxam
    fnstsw ax
    fstp st0
    and ah, 0x45                ; C3, C2, C0 (ignore sign)
    cmp ah, 0x40                ; only ±0 are false, even NaN is true
    ret
%endif

; Truncate with saturation. Return an exact integer, including INT_MAX.
%ifdef USE_TO_INT
vm_to_int:
    fucomi st0, st0
    jp .nan
    fxam
    fnstsw ax                   ; save sign before conversion, including infinity
    fldcw [vm_trunc]
    fistp dword [ebx]
%ifdef EXTENDED_PRECISION
    fldcw [vm_down]
%else
    fldcw [vm_nearest]
%endif
    cmp dword [ebx], 0x80000000 ; masked overflow or INT_MIN
    jne .ready
    test ah, 2
    jnz .ready
    dec dword [ebx]             ; positive overflow saturates at INT_MAX
.ready:
    fild dword [ebx]
    ret
.nan:
    fstp st0
    fldz
    ret
%endif
%ifndef INLINE_SCALARS
%ifdef USE_FLOOR
vm_floor:
%ifdef EXTENDED_PRECISION
    frndint
%else
    fldcw [vm_down]
    frndint
    fldcw [vm_nearest]
%endif
    ret
%endif
%endif
%ifdef USE_AFRACT
vm_phase_scale: dd 4294967296.0
vm_afract:
    fmul dword [vm_phase_scale]
%ifdef EXTENDED_PRECISION
    fldcw [vm_nearest]
%endif
    fistp qword [ebx]           ; nearest even, invalid gives 80000000:00000000
%ifdef EXTENDED_PRECISION
    fldcw [vm_down]
%endif
    and dword [ebx+4], 0        ; zero-extend the wrapped low dword
    fild qword [ebx]
    fdiv dword [vm_phase_scale]
    jmp vm_round
%endif

; At depth eight, spill the adjacent operand without narrowing it.
; The normal entry points may use one free x87 register.
%macro vm_full 1
%1_full:
    fxch st1
    fstp tword [vm_spill]
    call %1
    fld tword [vm_spill]
    fxch st1
    ret
%endmacro

%ifndef INLINE_FRACT
%ifdef USE_FRACT
%ifdef FULL_FRACT
vm_full vm_fract
%endif
vm_fract:
    fld st0
    frndint
    fsubp st1, st0
%ifndef EXTENDED_PRECISION
    ; x - nearest(x) is in [-0.5, 0.5]. Wrap negative remainders.
    ftst
    fnstsw ax
    sahf
    jnb .done
    fld1
    faddp st1, st0
.done:
%endif
    jmp vm_round
%endif

%endif
%ifndef INLINE_SCALARS
%ifdef USE_SIN
%ifdef FULL_SIN
vm_full vm_sin
%endif
vm_sin:
    fsin
%ifndef EXTENDED_PRECISION
    fnstsw ax
    test ah, 4
    jz vm_round
    ; FSIN leaves finite inputs of magnitude >= 2^63 unchanged.
    fldpi
    fadd st0, st0
    fxch st1
.reduce:
    fprem1
    fnstsw ax
    test ah, 4
    jnz .reduce
    fstp st1
    fsin
%endif
    jmp vm_round
%endif
%endif
%ifdef USE_EXP2
%ifdef FULL_EXP2
vm_full vm_exp2
%endif
vm_one: dd 1.0
%ifndef INLINE_EXP2
vm_exp2:
%ifndef EXTENDED_PRECISION
    fxam
    fnstsw ax
    and ah, 0x47                ; C3, C2, sign, C0
    cmp ah, 7
    je .negative_infinity
    cmp ah, 5
    je vm_round
%endif
    fld st0
    frndint
    fxch st1
    fsub st0, st1
    f2xm1
    fadd dword [vm_one]
    fscale
    fstp st1
    jmp vm_round
%ifndef EXTENDED_PRECISION
.negative_infinity:
    fstp st0
    fldz
    ret
%endif
%endif
%endif
