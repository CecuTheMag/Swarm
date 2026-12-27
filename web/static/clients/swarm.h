/* Write a program for Swarm in C.
 *
 * A program is a function from input bytes to output bytes. Swarm runs it on many devices, one part per
 * input, compiled to WebAssembly:
 *
 *     #include "swarm.h"
 *
 *     static int32_t run(const uint8_t *in, int32_t len, uint8_t *out) {
 *         for (int32_t i = 0; i < len; i++) out[i] = in[len - 1 - i];
 *         return len;               // how many bytes of `out` are the answer
 *     }
 *     SWARM_PROGRAM(run, 4096, 4096) // the longest input and output, in bytes
 *
 * Build it with clang and lld, and say how much memory it may use (at most 256 MiB):
 *
 *     clang --target=wasm32 -O2 -nostdlib -Wl,--no-entry -Wl,--max-memory=16777216 -o program.wasm program.c
 *
 * There is no standard library, clock, randomness, file or network: the same input always gives the same
 * output, on every device, and that is how Swarm checks the results. Take any pseudo-random numbers from
 * the input. `run` must not write past the output size declared; a negative answer or an input too long
 * fails the part.
 *
 * SPDX-License-Identifier: GPL-3.0-or-later
 */
#ifndef SWARM_H
#define SWARM_H

#include <stdint.h>

#define SWARM_EXPORT(name) __attribute__((export_name(name), used))

#define SWARM_PROGRAM(run, MAX_INPUT, MAX_OUTPUT)                             \
    static _Alignas(16) uint8_t swarm_in[MAX_INPUT];                          \
    static _Alignas(16) uint8_t swarm_out[MAX_OUTPUT];                        \
    static int32_t swarm_len;                                                 \
    SWARM_EXPORT("swarm_input") int32_t swarm_input(int32_t len) {            \
        if (len < 0 || len > (int32_t)sizeof swarm_in) __builtin_trap();      \
        swarm_len = len;                                                      \
        return (int32_t)(uintptr_t)swarm_in;                                  \
    }                                                                         \
    SWARM_EXPORT("swarm_run") int32_t swarm_run(void) {                       \
        int32_t len = run(swarm_in, swarm_len, swarm_out);                    \
        if (len < 0 || len > (int32_t)sizeof swarm_out) __builtin_trap();     \
        return len;                                                           \
    }                                                                         \
    SWARM_EXPORT("swarm_output") int32_t swarm_output(void) {                 \
        return (int32_t)(uintptr_t)swarm_out;                                 \
    }

/* Numbers in Swarm's inputs are little-endian. */
static inline uint32_t swarm_u32(const uint8_t *p) {
    return (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24;
}
static inline uint64_t swarm_u64(const uint8_t *p) {
    return (uint64_t)swarm_u32(p) | (uint64_t)swarm_u32(p + 4) << 32;
}
static inline void swarm_put_u64(uint8_t *p, uint64_t v) {
    for (int i = 0; i < 8; i++) p[i] = (uint8_t)(v >> (8 * i));
}

#endif
