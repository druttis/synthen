; ESI = patch PC, EDI = scalar and array storage, EBP = array descriptors.
; The evaluation stack is the x87 stack. EBX mirrors its types (low bit
; for ST0, 1 means int) with a sentinel bit immediately above the stack.
; Compiler-generated expressions use at most eight entries.
section .bss
vm_tmp: resq 1
vm_spill: rest 1
alignb 4

section .text
vm_nearest: dw 0x037f
vm_down:    dw 0x077f
vm_trunc:   dw 0x0f7f

; Relative words keep the jump table free of relocations. Unused handlers
; are not assembled. A hole in the opcode numbering costs just two bytes.
vm_table:
; EDX is reserved for the shared routine's operand map. Both scalar
; slots and array descriptors use this same local-to-instance map.
%macro vm_operand 1
    movzx %1, byte [esi]
%ifdef OP_CALL
    test edx, edx
    jz %%direct
    movzx %1, byte [edx + %1]
%%direct:
%endif
%endmacro

vm_run:
%ifdef OP_CALL
    xor edx, edx
%endif
    mov ebx, 1
vm_next:
    movzx eax, byte [esi]
    inc esi
    movzx eax, word [vm_table + eax*2]
    add eax, vm_run
    jmp eax

vm_do_END:
    ret

%ifdef OP_ACTIVE
; Only emitted at the end of the patch, outside shared routines.
vm_do_ACTIVE:
    movzx ecx, byte [esi]
    inc esi
    inc ecx
    xor edx, edx
.collect:
    movzx eax, byte [esi]
    inc esi
    or edx, [edi + eax*4]
    loop .collect
    add edx, edx             ; discard the sign bit, including negative zero
    setnz cl                 ; LOOP left ECX zero
    mov [frame_active], ecx
    jmp vm_next
%endif

%ifdef OP_CALL
; Calls never nest. Save only the PC after the 1..256 map bytes.
vm_do_CALL:
    lodsd
    movzx ecx, byte [esi]
    lea edx, [esi + 1]
    lea ecx, [esi + ecx + 2]
    push ecx
    lea esi, [patches_data + eax]
    jmp vm_next
vm_do_RETURN:
    pop esi
    xor edx, edx
    jmp vm_next
%endif

vm_push_int:
    lea ebx, [ebx*2 + 1]
    jmp vm_next
vm_push_float:
    add ebx, ebx
    jmp vm_next

; Float operations have f32 results, even in a long chain of expressions.
; Rounding in memory requires no additional x87 stack slot.
vm_round:
    fstp dword [vm_tmp]
    fld dword [vm_tmp]
    jmp vm_next

%macro vm_signal 3
    %ifdef OP_%1
vm_do_%1:
        %2 dword [%3]
        jmp vm_push_float
    %endif
%endmacro
vm_signal LEFT, fld, frame_input
vm_signal RIGHT, fld, frame_input + 4
vm_signal NOTE, fild, frame_note
vm_signal VELOCITY, fld, frame_velocity
vm_signal GATE, fild, frame_gate
vm_signal TRIGGER, fild, frame_trigger

%ifdef OP_PUSH
vm_do_PUSH:
    mov eax, esi
    sub eax, patches_data
    fld dword [normalized + eax*4]
    inc esi
    jmp vm_push_float
%endif
%ifdef OP_CONST
vm_do_CONST:
    fld dword [esi]
    add esi, 4
    jmp vm_push_float
%endif
%ifdef OP_INTEGER
vm_do_INTEGER:
    fild dword [esi]
    add esi, 4
    jmp vm_push_int
%endif
%ifdef OP_RANDOM
vm_do_RANDOM:
    call random_float
    jmp vm_push_float
%endif
%ifdef OP_DROP
vm_do_DROP:
    fstp st0
    shr ebx, 1
    jmp vm_next
%endif

%ifdef OP_LOAD
vm_do_LOAD:
    vm_operand eax
    inc esi
    fld dword [edi + eax*4]
    jmp vm_push_float
%endif
%ifdef OP_LOAD_INT
vm_do_LOAD_INT:
    vm_operand eax
    inc esi
    fild dword [edi + eax*4]
    jmp vm_push_int
%endif
%ifdef OP_STORE
vm_do_STORE:
    vm_operand eax
    inc esi
    shr ebx, 1
    jc .integer
    fstp dword [edi + eax*4]
    jmp vm_next
.integer:
    fistp dword [edi + eax*4]
    jmp vm_next
%endif

%ifdef OP_OUT
vm_do_OUT:
    lodsb
    shr ebx, 1
    ; OUT is issued at a statement boundary with one value on the stack.
    cmp al, 1
    je .right
    fld st0
    fadd dword [frame_output]
    fstp dword [frame_output]
    test al, al
    jz .pop
.right:
    fadd dword [frame_output + 4]
    fstp dword [frame_output + 4]
    jmp vm_next
.pop:
    fstp st0
    jmp vm_next
%endif

; The compiler inserts casts before binary operators. Thus both arguments
; always have the same type. Extended precision represents the product of
; two signed dwords exactly. Reload just its low dword for wrapping i32.
%macro vm_arithmetic 2
    %ifdef OP_%1
vm_do_%1:
        %2 st1, st0
        shr ebx, 1
        jnc vm_round
        %ifidni %1, DIV
            ; Masked integer conversion of infinity or NaN yields an
            ; indefinite qword whose low dword is zero (division by zero).
            fldcw [vm_trunc]
            fistp qword [vm_tmp]
            fldcw [vm_nearest]
        %else
            fistp qword [vm_tmp]
        %endif
        fild dword [vm_tmp]
        jmp vm_next
    %endif
%endmacro
vm_arithmetic ADD, faddp
vm_arithmetic SUB, fsubp
vm_arithmetic MUL, fmulp
vm_arithmetic DIV, fdivp

%macro vm_extreme 2
    %ifdef OP_%1
vm_do_%1:
        shr ebx, 1
        fucomi st0, st0
        jp %%keep_left
        fucomi st0, st1
        jp %%keep_right
        %2 %%keep_right
%%keep_left:
        fstp st0
        jmp vm_next
%%keep_right:
        fstp st1
        jmp vm_next
    %endif
%endmacro
vm_extreme MIN, jb
vm_extreme MAX, ja

%macro vm_sign 2
    %ifdef OP_%1
vm_do_%1:
        %2
        test bl, 1
        jz vm_next
        ; abs(INT_MIN) and -INT_MIN both wrap back to INT_MIN.
        fistp qword [vm_tmp]
        fild dword [vm_tmp]
        jmp vm_next
    %endif
%endmacro
vm_sign NEG, fchs
vm_sign ABS, fabs

; ST0 holds the right operand, so the conditions are reversed.
%macro vm_compare 3
    %ifdef OP_%1
vm_do_%1:
        fucomip st0, st1
        fstp st0
        %2 al
        %ifidni %3, ordered
            setnp ah
            and al, ah
        %elifidni %3, unordered
            setp ah
            or al, ah
        %endif
        shr ebx, 2
        jmp vm_boolean
    %endif
%endmacro
vm_compare LT, seta, normal
vm_compare LE, setae, normal
vm_compare GT, setb, ordered
vm_compare GE, setbe, ordered
vm_compare EQ, sete, ordered
vm_compare NE, setne, unordered

; NaN counts as true, like x != 0.0. No extra x87 slot is available at
; depth eight, so compare against zero with FTST rather than FLDZ.
%macro vm_truth 1
    ftst
    fnstsw ax
    sahf
    fstp st0
    setne %1
    setp al
    or %1, al
%endmacro
%macro vm_logic 2
    %ifdef OP_%1
vm_do_%1:
        vm_truth cl
        vm_truth ch
        %2 cl, ch
        mov al, cl
        shr ebx, 2
        jmp vm_boolean
    %endif
%endmacro
vm_logic AND, and
vm_logic OR, or
%ifdef OP_NOT
vm_do_NOT:
    vm_truth cl
    xor cl, 1
    mov al, cl
    shr ebx, 1
    jmp vm_boolean
%endif
vm_boolean:
    movzx eax, al
    mov [vm_tmp], eax
    fild dword [vm_tmp]
    jmp vm_push_int

%ifdef OP_JZ
vm_do_JZ:
    shr ebx, 1
    vm_truth cl
    movzx eax, word [esi]
    lea esi, [esi + 2]
    jnz vm_next
    add esi, eax
    jmp vm_next
%endif
%ifdef OP_JMP
vm_do_JMP:
    movzx eax, word [esi]
    lea esi, [esi + eax + 2]
    jmp vm_next
%endif
%ifdef OP_NEXT
vm_do_NEXT:
    vm_operand eax
    inc dword [edi + eax*4]
    mov ecx, [edi + eax*4]
    cmp ecx, [esi + 1]
    movzx eax, word [esi + 5]
    lea esi, [esi + 7]
    jge vm_next
    sub esi, eax
    jmp vm_next
%endif

%ifdef OP_TO_FLOAT
vm_do_TO_FLOAT:
    and ebx, -2
    jmp vm_round
%endif
%ifdef OP_TO_INT
vm_do_TO_INT:
    or ebx, 1
    fstp dword [vm_tmp]
    mov ecx, [vm_tmp]
    mov eax, ecx
    and eax, 0x7fffffff
    cmp eax, 0x7f800000
    ja .nan
    cmp eax, 0x4f000000
    jae .saturate
    fld dword [vm_tmp]
    fldcw [vm_trunc]
    fistp dword [vm_tmp]
    fldcw [vm_nearest]
    fild dword [vm_tmp]
    jmp vm_next
.nan:
    fldz
    jmp vm_next
.saturate:
    sar ecx, 31
    xor ecx, 0x7fffffff
    mov [vm_tmp], ecx
    fild dword [vm_tmp]
    jmp vm_next
%endif
%ifdef OP_FLOOR
vm_do_FLOOR:
    fldcw [vm_down]
    frndint
    fldcw [vm_nearest]
    jmp vm_next
%endif
%ifdef OP_FRACT
vm_do_FRACT:
    fst dword [vm_tmp]
    fldcw [vm_down]
    frndint
    fldcw [vm_nearest]
    fsubr dword [vm_tmp]
    jmp vm_round
%endif

; Make room for one scratch register only when all eight slots are occupied.
%macro vm_make_room 0
    cmp ebx, 256
    jb %%ready
    fxch st1
    fstp tword [vm_spill]
%%ready:
%endmacro
%macro vm_restore_room 0
    cmp ebx, 256
    jb vm_round
    fld tword [vm_spill]
    fxch st1
    jmp vm_round
%endmacro

%ifdef OP_SIN
vm_do_SIN:
    fsin
    fnstsw ax
    test ah, 4
    jz vm_round
    ; FSIN leaves finite inputs of magnitude >= 2^63 unchanged.
    vm_make_room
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
    vm_restore_room
%endif
%ifdef OP_EXP2
vm_one: dd 1.0
vm_do_EXP2:
    fst dword [vm_tmp]
    mov eax, [vm_tmp]
    cmp eax, 0xff800000
    je .negative_infinity
    cmp eax, 0x7f800000
    je vm_next
    vm_make_room
    fld st0
    frndint
    fxch st1
    fsub st0, st1
    f2xm1
    fadd dword [vm_one]
    fscale
    fstp st1
    vm_restore_room
.negative_infinity:
    fstp st0
    fldz
    jmp vm_next
%endif

; Packed descriptor = dd offset in dwords, dd element count, db integer flag.
%macro vm_array 0
    vm_operand ecx
    inc esi
    lea ecx, [ecx + ecx*8]
    add ecx, ebp
    fistp dword [vm_tmp]
    mov eax, [vm_tmp]
    shr ebx, 1
    cmp eax, [ecx + 4]
%endmacro
%ifdef OP_INDEX
vm_do_INDEX:
    vm_array
    jae .zero
    add eax, [ecx]
    cmp byte [ecx + 8], 0
    jne .int
    fld dword [edi + eax*4]
    jmp vm_push_float
.int:
    fild dword [edi + eax*4]
    jmp vm_push_int
.zero:
    fldz
    add ebx, ebx
    or bl, [ecx + 8]
    jmp vm_next
%endif
%ifdef OP_SET_INDEX
vm_do_SET_INDEX:
    shr ebx, 1
    jc .int
    fstp dword [vm_tmp + 4]
    jmp .store
.int:
    fistp dword [vm_tmp + 4]
.store:
    vm_array
    jae vm_next
    add eax, [ecx]
    mov ecx, [vm_tmp + 4]
    mov [edi + eax*4], ecx
    jmp vm_next
%endif
