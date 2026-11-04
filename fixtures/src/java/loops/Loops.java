package fx.java.loops;

import java.util.List;

/** Loop shapes: for, while, do-while, labels, infinite loops and loop exits. */
public class Loops {

    /** Plain counted for loop. */
    public static int sumTo(int n) {
        int s = 0;
        for (int i = 1; i <= n; i++) {
            s += i;
        }
        return s;
    }

    /** Counting down with a step. */
    public static int countDown(int n) {
        int steps = 0;
        for (int i = n; i > 0; i -= 3) {
            steps++;
        }
        return steps;
    }

    /** Two induction variables. */
    public static int twoVars(int n) {
        int acc = 0;
        for (int i = 0, j = n; i < j; i++, j--) {
            acc += i * j;
        }
        return acc;
    }

    /** while with the condition at the top. */
    public static int collatz(int n) {
        int steps = 0;
        while (n != 1) {
            if ((n & 1) == 0) {
                n = n / 2;
            } else {
                n = 3 * n + 1;
            }
            steps++;
        }
        return steps;
    }

    /** do-while runs the body at least once. */
    public static int digits(int n) {
        int count = 0;
        do {
            n /= 10;
            count++;
        } while (n != 0);
        return count;
    }

    /** break and continue without labels. */
    public static int firstNegativeIndex(int[] xs) {
        int found = -1;
        for (int i = 0; i < xs.length; i++) {
            if (xs[i] == 0) {
                continue;
            }
            if (xs[i] < 0) {
                found = i;
                break;
            }
        }
        return found;
    }

    /** Labeled break out of nested loops. */
    public static int findPair(int[][] grid, int target) {
        int hits = 0;
        outer:
        for (int i = 0; i < grid.length; i++) {
            for (int j = 0; j < grid[i].length; j++) {
                if (grid[i][j] == target) {
                    hits = i * 100 + j;
                    break outer;
                }
            }
        }
        return hits;
    }

    /** Labeled continue restarts the outer loop. */
    public static int rowsWithoutZero(int[][] grid) {
        int rows = 0;
        outer:
        for (int[] row : grid) {
            for (int v : row) {
                if (v == 0) {
                    continue outer;
                }
            }
            rows++;
        }
        return rows;
    }

    /** Infinite loop with the only exit being a return inside. */
    public static int loopUntilReturn(int seed) {
        int x = seed;
        while (true) {
            x = (x * 1103515245 + 12345) & 0x7fffffff;
            if (x % 97 == 0) {
                return x;
            }
        }
    }

    /** for(;;) with a break in the middle of the body. */
    public static int breakInMiddle(int[] xs) {
        int i = 0;
        int sum = 0;
        for (;;) {
            if (i >= xs.length) {
                break;
            }
            sum += xs[i];
            i++;
            if (sum > 1000) {
                break;
            }
        }
        return sum;
    }

    /** Enhanced for over an Iterable: invoke-interface on Iterator. */
    public static int total(List<Integer> xs) {
        int t = 0;
        for (int x : xs) {
            t += x;
        }
        return t;
    }

    /** Enhanced for over an array with a wide element type. */
    public static long totalLongs(long[] xs) {
        long t = 0;
        for (long x : xs) {
            t += x;
        }
        return t;
    }

    /** Nested loops with independent exits. */
    public static int triangle(int n) {
        int cells = 0;
        for (int i = 0; i < n; i++) {
            int j = 0;
            while (j <= i) {
                cells++;
                j++;
            }
        }
        return cells;
    }

    /** Loop with a compound condition and a side effect in the condition. */
    public static int scan(int[] xs, int limit) {
        int i = 0;
        int acc = 0;
        while (i < xs.length && (acc += xs[i++]) < limit) {
            // the body is empty; the condition does the work
        }
        return acc;
    }

    /** A loop whose body is only a conditional return. */
    public static boolean contains(int[] xs, int v) {
        for (int x : xs) {
            if (x == v) {
                return true;
            }
        }
        return false;
    }

    /** do-while with break and continue. */
    public static int doWhileExits(int n) {
        int i = 0;
        int acc = 0;
        do {
            i++;
            if (i % 3 == 0) {
                continue;
            }
            if (acc > 50) {
                break;
            }
            acc += i;
        } while (i < n);
        return acc;
    }

    /** Loop variable captured after the loop. */
    public static int lastIndexBelow(int[] xs, int limit) {
        int i;
        for (i = 0; i < xs.length; i++) {
            if (xs[i] >= limit) {
                break;
            }
        }
        return i;
    }

    /** Loop driven by a long counter and a double accumulator. */
    public static double series(long terms) {
        double acc = 0;
        for (long k = 1; k <= terms; k++) {
            acc += 1.0 / (k * k);
        }
        return acc;
    }

    /** while(true) with a labeled break from an inner switch-free nested loop. */
    public static int searchGrid(int[][] grid) {
        int r = 0;
        search:
        while (true) {
            for (int[] row : grid) {
                for (int v : row) {
                    if (v < 0) {
                        break search;
                    }
                    r += v;
                }
            }
            if (r > 10000) {
                break;
            }
        }
        return r;
    }
}
