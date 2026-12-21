/*
 * vec.h picks the network's kernels from the compiler's target macros: its
 * AVX ones on any x86-64, where SSE2 is always on, and its NEON ones on ARM.
 * Those round differently from the generic kernels (the AVX ones also
 * quantise their input with a bias the generic ones lack), and the generic
 * kernels give the bits the web's binary gives. Hiding the target from
 * vec.h makes every build take them. The compiler still emits what the
 * target has: only the headers stop choosing by it.
 */
#ifndef STELLARR_RNNOISE_GENERIC_H
#define STELLARR_RNNOISE_GENERIC_H

/* The system headers first, while the target macros still describe it. */
#include <math.h>
#include <stdlib.h>
#include <string.h>

#undef __SSE__
#undef __SSE2__
#undef __SSE4_1__
#undef __AVX__
#undef __AVX2__
#ifndef DISABLE_NEON
#define DISABLE_NEON
#endif

#endif
