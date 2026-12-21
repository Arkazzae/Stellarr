/*
 * Forced into every C file of an MSVC build. The recipes' stand-ins for
 * SpeexDSP's error handlers trap with a GCC and Clang builtin; MSVC has no
 * such builtin, and aborting does what the trap does.
 */
#ifndef STELLARR_MSVC_H
#define STELLARR_MSVC_H
#include <stdlib.h>
#define __builtin_trap() abort()
#endif
