; SPEC.md §7 – Kompilering och 4K-export
bits 32
section .data
patches_data:
    dw patch_0 - patches_data
patch_0:
    db 0
section .text
global _probe
_probe:
    sub esp, 108
    fnsave [esp]
    frstor [esp]
    add esp, 108
    ret
