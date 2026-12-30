#include <cstdio>

// Prints a greeting.
int main() {
    int count = 3;
    for (int i = 0; i < count; ++i)
        std::puts("Hello");
    return 0;
}

static int helper(int x) {
    return x * 2;
}
