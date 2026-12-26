; Unary helpers for generated node routines. Preserve ESI, EDI, EBP
; and all x87 values below ST0. The player runs with CW = 037fh.
section .bss
vm_spill: rest 1
alignb 4

section .text
vm_nearest: dw 0x037f
vm_down:    dw 0x077f
vm_trunc:   dw 0x0f7f

vm_round:
%ifndef EXTENDED_PRECISION
    fstp dword [ebx]
    fld dword [ebx]
%endif
    ret

; Truncate with saturation. Return an exact integer, including INT_MAX.
%ifdef USE_TO_INT
vm_to_int:
    fstp dword [ebx]
    mov ecx, [ebx]
    mov eax, ecx
    and eax, 0x7fffffff
    cmp eax, 0x7f800000
    ja .nan
    cmp eax, 0x4f000000
    jae .saturate
    fld dword [ebx]
    fldcw [vm_trunc]
    fistp dword [ebx]
    fldcw [vm_nearest]
    fild dword [ebx]
    ret
.nan:
    fldz
    ret
.saturate:
    sar ecx, 31
    xor ecx, 0x7fffffff
    mov [ebx], ecx
    fild dword [ebx]
    ret
%endif
%ifdef USE_FLOOR
vm_floor:
    fldcw [vm_down]
    frndint
    fldcw [vm_nearest]
    ret
%endif
%ifdef USE_AFRACT
vm_phase_scale: dd 4294967296.0
vm_afract:
    fmul dword [vm_phase_scale]
    fistp qword [ebx]           ; nearest even, invalid gives 80000000:00000000
    and dword [ebx+4], 0        ; zero-extend the wrapped low dword
    fild qword [ebx]
    fdiv dword [vm_phase_scale]
    jmp vm_round
%endif
%ifdef USE_FRACT
vm_fract:
    fst dword [ebx]
    fldcw [vm_down]
    frndint
    fldcw [vm_nearest]
    fsubr dword [ebx]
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

%ifdef USE_SIN
%ifdef FULL_SIN
vm_full vm_sin
%endif
vm_sin:
    fsin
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
    jmp vm_round
%endif
%ifdef USE_EXP2
%ifdef FULL_EXP2
vm_full vm_exp2
%endif
vm_one: dd 1.0
vm_exp2:
    fst dword [ebx]
    mov eax, [ebx]
    cmp eax, 0xff800000
    je .negative_infinity
    cmp eax, 0x7f800000
    je vm_round
    fld st0
    frndint
    fxch st1
    fsub st0, st1
    f2xm1
    fadd dword [vm_one]
    fscale
    fstp st1
    jmp vm_round
.negative_infinity:
    fstp st0
    fldz
    ret
%endif
