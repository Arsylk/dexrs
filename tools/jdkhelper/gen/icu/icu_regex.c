/*
 * ICU4C's answers for the regex differential check of the JVM helper (docs/DEOBF.md section
 * 3.6, P9; gen/icu_regex_check.sh). Reads one case per line from standard input, the pattern and
 * the input separated by a tab (both printable ASCII), compiles the pattern with no flags as
 * libcore's Pattern.compile(regex) does, and writes one line per case:
 *
 *   ! <error>                                the pattern does not compile
 *   <matches> | <find> ... | <status>        otherwise
 *
 * <matches> is 1 or 0 (uregex_matches from index 0), or !<error>; each <find> is one match of
 * the uregex_findNext loop as start,end followed by start,end of every group (-1,-1 for a group
 * without a match); <status> is ok or !<error> of the find loop. The backtrack stack keeps ICU's
 * default limit, which libcore does not change; the time limit (argument 1, in ICU's match
 * steps, 0 for none) stands in for a call that never returns on the device.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unicode/uregex.h>
#include <unicode/utypes.h>

static UChar *widen(const char *s, int32_t n) {
    UChar *u = malloc(sizeof(UChar) * (size_t) (n + 1));
    if (u == NULL) {
        exit(3);
    }
    for (int32_t i = 0; i < n; i++) {
        u[i] = (UChar) (unsigned char) s[i];
    }
    u[n] = 0;
    return u;
}

int main(int argc, char **argv) {
    int32_t limit = argc > 1 ? atoi(argv[1]) : 0;
    char *line = NULL;
    size_t cap = 0;
    ssize_t len;
    while ((len = getline(&line, &cap, stdin)) >= 0) {
        if (len > 0 && line[len - 1] == '\n') {
            line[--len] = 0;
        }
        char *tab = strchr(line, '\t');
        if (tab == NULL) {
            fprintf(stderr, "a line without a tab\n");
            return 2;
        }
        *tab = 0;
        const char *pattern = line;
        const char *input = tab + 1;
        int32_t plen = (int32_t) strlen(pattern);
        int32_t ilen = (int32_t) strlen(input);
        UChar *upat = widen(pattern, plen);
        UChar *uin = widen(input, ilen);
        UErrorCode status = U_ZERO_ERROR;
        UParseError pe;
        /* -1: the pattern is NUL-terminated (uregex_open refuses a length of 0, which
         * RegexPattern::compile accepts). */
        URegularExpression *re = uregex_open(upat, -1, UREGEX_ERROR_ON_UNKNOWN_ESCAPES, &pe, &status);
        if (U_FAILURE(status)) {
            printf("! %s\n", u_errorName(status));
            free(upat);
            free(uin);
            continue;
        }
        if (limit > 0) {
            uregex_setTimeLimit(re, limit, &status);
        }
        uregex_setText(re, uin, ilen, &status);
        uregex_setRegion(re, 0, ilen, &status);
        int32_t groups = uregex_groupCount(re, &status);
        UBool m = uregex_matches(re, -1, &status);
        if (U_FAILURE(status)) {
            printf("!%s |", u_errorName(status));
        } else {
            printf("%d |", m ? 1 : 0);
        }
        status = U_ZERO_ERROR;
        uregex_reset(re, 0, &status);
        uregex_setRegion(re, 0, ilen, &status);
        int found = 0;
        while (uregex_findNext(re, &status)) {
            printf(" %d,%d", uregex_start(re, 0, &status), uregex_end(re, 0, &status));
            for (int32_t g = 1; g <= groups; g++) {
                printf(",%d,%d", uregex_start(re, g, &status), uregex_end(re, g, &status));
            }
            if (++found > 100000) {
                break;
            }
        }
        if (U_FAILURE(status)) {
            printf(" | !%s\n", u_errorName(status));
        } else {
            printf(" | ok\n");
        }
        fflush(stdout);
        uregex_close(re);
        free(upat);
        free(uin);
    }
    free(line);
    return 0;
}
