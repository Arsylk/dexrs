# Try ranges and handler lists in shapes a compiler rarely produces: deep nesting, two
# ranges sharing one handler list, catch-all, a handler that is itself covered by a try,
# and a try range ending exactly where a payload begins.
.class public Lfx/smali/trycatch/TryCatch;
.super Ljava/lang/Object;
.source "TryCatch.smali"

.method public static constructor <clinit>()V
    .registers 0
    return-void
.end method

# four nested try ranges, each with its own handler, innermost first
.method public static deep(I)I
    .registers 3
    const/4 v0, 0x0
    :t1_start
    add-int/lit8 v0, v0, 0x1
    :t2_start
    add-int/lit8 v0, v0, 0x2
    :t3_start
    add-int/lit8 v0, v0, 0x3
    :t4_start
    div-int v0, v0, p0
    :t4_end
    .catch Ljava/lang/ArithmeticException; {:t4_start .. :t4_end} :h4
    add-int/lit8 v0, v0, 0x4
    :t3_end
    .catch Ljava/lang/IllegalStateException; {:t3_start .. :t3_end} :h3
    add-int/lit8 v0, v0, 0x5
    :t2_end
    .catch Ljava/lang/RuntimeException; {:t2_start .. :t2_end} :h2
    add-int/lit8 v0, v0, 0x6
    :t1_end
    .catch Ljava/lang/Throwable; {:t1_start .. :t1_end} :h1
    return v0
    :h4
    move-exception v1
    const/4 v0, -0x4
    return v0
    :h3
    move-exception v1
    const/4 v0, -0x3
    return v0
    :h2
    move-exception v1
    const/4 v0, -0x2
    return v0
    :h1
    move-exception v1
    const/4 v0, -0x1
    return v0
.end method

# one range with several typed handlers plus a catch-all
.method public static multi(Ljava/lang/Object;I)I
    .registers 4
    :start
    check-cast p0, Ljava/lang/String;
    invoke-virtual {p0}, Ljava/lang/String;->length()I
    move-result v0
    div-int/2addr v0, p1
    :end
    .catch Ljava/lang/ClassCastException; {:start .. :end} :cast
    .catch Ljava/lang/ArithmeticException; {:start .. :end} :arith
    .catch Ljava/lang/NullPointerException; {:start .. :end} :npe
    .catchall {:start .. :end} :any
    return v0
    :cast
    move-exception v1
    const/4 v0, 0x1
    return v0
    :arith
    move-exception v1
    const/4 v0, 0x2
    return v0
    :npe
    move-exception v1
    const/4 v0, 0x3
    return v0
    :any
    move-exception v1
    const/4 v0, 0x4
    return v0
.end method

# two separate ranges with identical handler lists: the writer can share one
# encoded_catch_handler between the two try items
.method public static shared(II)I
    .registers 4
    const/4 v0, 0x0
    :a_start
    div-int v0, p0, p1
    :a_end
    .catch Ljava/lang/ArithmeticException; {:a_start .. :a_end} :arith
    .catchall {:a_start .. :a_end} :any
    add-int/lit8 v0, v0, 0x1
    :b_start
    div-int v1, p1, p0
    add-int/2addr v0, v1
    :b_end
    .catch Ljava/lang/ArithmeticException; {:b_start .. :b_end} :arith
    .catchall {:b_start .. :b_end} :any
    return v0
    :arith
    move-exception v1
    const/4 v0, -0x1
    return v0
    :any
    move-exception v1
    const/4 v0, -0x2
    return v0
.end method

# catch-all only
.method public static catchAll(Ljava/lang/Runnable;)I
    .registers 2
    :start
    invoke-interface {p0}, Ljava/lang/Runnable;->run()V
    :end
    .catchall {:start .. :end} :any
    const/4 v0, 0x0
    return v0
    :any
    move-exception v0
    const/4 v0, 0x1
    return v0
.end method

# a handler that is itself inside another try range, whose handler is inside a third
.method public static handlerInTry(I)I
    .registers 3
    const/4 v0, 0x0
    :outer_start
    :inner_start
    div-int v0, v0, p0
    :inner_end
    .catch Ljava/lang/ArithmeticException; {:inner_start .. :inner_end} :inner_handler
    return v0
    :inner_handler
    move-exception v1
    const/4 v0, 0x1
    div-int v0, v0, p0
    :outer_end
    .catch Ljava/lang/RuntimeException; {:outer_start .. :outer_end} :outer_handler
    return v0
    :outer_handler
    move-exception v1
    :third_start
    const/4 v0, 0x2
    invoke-virtual {v1}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v1}, Ljava/lang/String;->length()I
    move-result v0
    :third_end
    .catch Ljava/lang/NullPointerException; {:third_start .. :third_end} :third_handler
    return v0
    :third_handler
    move-exception v1
    const/4 v0, 0x3
    return v0
.end method

# a try range that ends exactly where an array payload begins
.method public static endsAtPayload(I)[I
    .registers 3
    const/4 v0, 0x3
    new-array v0, v0, [I
    :start
    fill-array-data v0, :table
    div-int v1, p0, p0
    goto :after
    :end
    .catch Ljava/lang/ArithmeticException; {:start .. :end} :handler
    :table
    .array-data 4
        0x1 0x2 0x3
    .end array-data
    :after
    return-object v0
    :handler
    move-exception v1
    const/4 v0, 0x0
    return-object v0
.end method

# handler that rethrows, and a handler whose range covers a move-exception of another
.method public static rethrow(Ljava/lang/Runnable;)V
    .registers 2
    :start
    invoke-interface {p0}, Ljava/lang/Runnable;->run()V
    :end
    .catch Ljava/lang/RuntimeException; {:start .. :end} :handler
    return-void
    :handler
    :inner_start
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->fillInStackTrace()Ljava/lang/Throwable;
    throw v0
    :inner_end
    .catch Ljava/lang/Error; {:inner_start .. :inner_end} :error
    :error
    move-exception v0
    throw v0
.end method

# the whole method body is one try range with the handler falling through into it
.method public static wholeBody(I)I
    .registers 3
    :start
    const/4 v0, 0x1
    :loop
    div-int v0, v0, p0
    add-int/lit8 p0, p0, -0x1
    if-gtz p0, :loop
    return v0
    :end
    .catch Ljava/lang/ArithmeticException; {:start .. :end} :handler
    :handler
    move-exception v1
    const/4 v0, 0x0
    return v0
.end method

# many small adjacent try ranges with distinct handlers
.method public static adjacent(I)I
    .registers 3
    const/4 v0, 0x0
    :r1s
    div-int v0, v0, p0
    :r1e
    .catch Ljava/lang/ArithmeticException; {:r1s .. :r1e} :h1
    :r2s
    div-int v0, v0, p0
    :r2e
    .catch Ljava/lang/ArithmeticException; {:r2s .. :r2e} :h2
    :r3s
    div-int v0, v0, p0
    :r3e
    .catch Ljava/lang/ArithmeticException; {:r3s .. :r3e} :h3
    return v0
    :h1
    move-exception v1
    const/4 v0, 0x1
    return v0
    :h2
    move-exception v1
    const/4 v0, 0x2
    return v0
    :h3
    move-exception v1
    const/4 v0, 0x3
    return v0
.end method

# monitor-enter with the monitor-exit in a catch-all, as javac emits for synchronized
.method public static locked(Ljava/lang/Object;Ljava/lang/Runnable;)V
    .registers 3
    monitor-enter p0
    :start
    invoke-interface {p1}, Ljava/lang/Runnable;->run()V
    monitor-exit p0
    :end
    .catchall {:start .. :end} :unlock
    return-void
    :unlock
    move-exception v0
    monitor-exit p0
    throw v0
.end method
