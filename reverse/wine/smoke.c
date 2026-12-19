#include <stdio.h>

int main(void) {
    fputs("SMOKE_OK", stdout);
    fflush(stdout);
    return 42;
}
