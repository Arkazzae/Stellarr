/*
 * GTCRN's front end (upstream/gtcrn/gtcrn_dsp.c) is written for Emscripten
 * and includes its header for one macro, which keeps the entry points in the
 * WebAssembly module. A native static library keeps every function it
 * exports, so the macro stands for nothing here.
 */
#ifndef STELLARR_EMSCRIPTEN_H
#define STELLARR_EMSCRIPTEN_H
#define EMSCRIPTEN_KEEPALIVE
#endif
