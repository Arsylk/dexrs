// java-loops Lfx/java/loops/Loops;->findPair([[II)I
// tier 1 (expression); verify: ok
package fx.java.loops;

public class Loops {
    public static int findPair(int[][] grid, int target) {
        int hits = 0;
        int i = 0;
        label0: {
            int j;
            label2: while (true) {
                if (i >= grid.length) {
                    break label0;
                }
                j = 0;
                while (j < grid[i].length) {
                    if (grid[i][j] == target) {
                        break label2;
                    }
                    j = j + 1;
                }
                i = i + 1;
            }
            hits = i * 100 + j;
        }
        return hits;
    }
}
