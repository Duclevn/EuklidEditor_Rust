#include <cstdio>
#include <string>

// Prints a greeting.
int main() {
    int count = 5;
    for (int i = 0; i < count; ++i)
        std::puts("Hello, world");
    return 0;
}

static int helper(int x) {
    // doubled
    return x * 2;
}
