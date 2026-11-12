#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <stdlib.h>
#include "fdlibm.h"
/* Reads pairs of doubles (raw bits, little-endian) from stdin, writes f(x[,y]) bits for each
   function in a fixed order. argv[1] = function name. */
static double bits(uint64_t b) { double d; memcpy(&d, &b, 8); return d; }
int main(int argc, char **argv) {
  const char *f = argv[1];
  uint64_t in[2];
  while (fread(in, 8, 2, stdin) == 2) {
    double x = bits(in[0]), y = bits(in[1]), r;
    if (!strcmp(f, "sin")) r = ieee_sin(x);
    else if (!strcmp(f, "cos")) r = ieee_cos(x);
    else if (!strcmp(f, "tan")) r = ieee_tan(x);
    else if (!strcmp(f, "asin")) r = ieee_asin(x);
    else if (!strcmp(f, "acos")) r = ieee_acos(x);
    else if (!strcmp(f, "atan")) r = ieee_atan(x);
    else if (!strcmp(f, "exp")) r = ieee_exp(x);
    else if (!strcmp(f, "log")) r = ieee_log(x);
    else if (!strcmp(f, "log10")) r = ieee_log10(x);
    else if (!strcmp(f, "cbrt")) r = ieee_cbrt(x);
    else if (!strcmp(f, "sinh")) r = ieee_sinh(x);
    else if (!strcmp(f, "cosh")) r = ieee_cosh(x);
    else if (!strcmp(f, "tanh")) r = ieee_tanh(x);
    else if (!strcmp(f, "expm1")) r = ieee_expm1(x);
    else if (!strcmp(f, "log1p")) r = ieee_log1p(x);
    else if (!strcmp(f, "atan2")) r = ieee_atan2(x, y);
    else if (!strcmp(f, "hypot")) r = ieee_hypot(x, y);
    else if (!strcmp(f, "pow")) r = ieee_pow(x, y);
    else return 2;
    fwrite(&r, 8, 1, stdout);
  }
  return 0;
}
