/*
 * Takes the place of RNNoise's src/nnet_default.c, which instantiates the
 * network's layer code (nnet_arch.h) with vec.h's kernels, as the web's
 * recipe (artifacts/recipes/rnnoise/nnet_simd.c) does. That one swaps two
 * kernels for WebAssembly SIMD versions that give the generic kernels' bits;
 * this takes the generic kernels themselves. See rnnoise_generic.h.
 */
#include "rnnoise_generic.h"
#define RTCD_ARCH c
#include "nnet_arch.h"
