.text
.globl _call_engine
.def _call_engine; .scl 2; .type 32; .endef
_call_engine:
    pushl %ebp
    movl %esp, %ebp
    pushl %ebx
    pushl %esi
    pushl %edi
    pushl %ecx
    movl 8(%ebp), %esi
    movl %esp, 0(%esi)
    movl 32(%ebp), %edx
    movl 28(%ebp), %ecx
    testl %edx, %edx
    jz 2f
1:
    decl %edx
    movl 0(%ecx,%edx,4), %eax
    pushl %eax
    testl %edx, %edx
    jnz 1b
2:
    movl 8(%ebp), %esi
    movl %esp, 4(%esi)
    pushl $0x027f
    fldcw 0(%esp)
    addl $4, %esp
    movl 24(%ebp), %ecx
    movl 20(%ebp), %edx
    movl 16(%ebp), %eax
    call *12(%ebp)
    movl 8(%ebp), %esi
    movl %eax, 8(%esi)
    movl %edx, 12(%esi)
    movl %ecx, 16(%esi)
    fstpt 24(%esi)
    fnstcw 34(%esi)
    movl %esp, %ecx
    subl 4(%esi), %ecx
    movl %ecx, 20(%esi)
    movl 0(%esi), %esp
    pushl $0x037f
    fldcw 0(%esp)
    addl $4, %esp
    leal -16(%ebp), %esp
    popl %ecx
    popl %edi
    popl %esi
    popl %ebx
    popl %ebp
    ret
