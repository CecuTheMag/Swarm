/* Counts the primes below a bound, split into blocks: the example in Rust (primes/), in C.
 *
 * Part i gets i (4 bytes) and the block's size (8 bytes), and gives the number of primes in
 * [i*block, (i+1)*block) as 8 bytes. */
#include "../../web/static/clients/swarm.h"

static int is_prime(uint64_t n) {
    if (n < 4) return n >= 2;
    if (n % 2 == 0 || n % 3 == 0) return 0;
    for (uint64_t p = 5; p * p <= n; p += 6) {
        if (n % p == 0 || n % (p + 2) == 0) return 0;
    }
    return 1;
}

static int32_t run(const uint8_t *in, int32_t len, uint8_t *out) {
    if (len != 12) return -1;
    uint64_t block = swarm_u64(in + 4);
    uint64_t start = swarm_u32(in) * block;
    uint64_t count = 0;
    for (uint64_t n = start; n < start + block; n++) count += is_prime(n);
    swarm_put_u64(out, count);
    return 8;
}

SWARM_PROGRAM(run, 12, 8)
