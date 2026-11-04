.class public Lfx/smali/trycatch/TryCatch;
.super Ljava/lang/Object;
.source "TryCatch.smali"


# direct methods
.method public static constructor <clinit>()V
    .registers 0

    return-void
.end method

.method public static adjacent(I)I
    .registers 3

    const/4 v0, 0x0

    :try_start_0
    div-int v0, v0, p0
    :try_end_0
    .catch Ljava/lang/ArithmeticException; {:try_start_0 .. :try_end_0} :catch_0

    :try_start_1
    div-int v0, v0, p0
    :try_end_1
    .catch Ljava/lang/ArithmeticException; {:try_start_1 .. :try_end_1} :catch_1

    :try_start_2
    div-int v0, v0, p0
    :try_end_2
    .catch Ljava/lang/ArithmeticException; {:try_start_2 .. :try_end_2} :catch_2

    return v0

    :catch_0
    move-exception v1

    const/4 v0, 0x1

    return v0

    :catch_1
    move-exception v1

    const/4 v0, 0x2

    return v0

    :catch_2
    move-exception v1

    const/4 v0, 0x3

    return v0
.end method

.method public static catchAll(Ljava/lang/Runnable;)I
    .registers 2

    :try_start_0
    invoke-interface {p0}, Ljava/lang/Runnable;->run()V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    const/4 v0, 0x0

    return v0

    :catchall_0
    move-exception v0

    const/4 v0, 0x1

    return v0
.end method

.method public static deep(I)I
    .registers 3

    const/4 v0, 0x0

    :try_start_0
    add-int/lit8 v0, v0, 0x1
    :try_end_0
    .catch Ljava/lang/Throwable; {:try_start_0 .. :try_end_0} :catch_3

    :try_start_1
    add-int/lit8 v0, v0, 0x2
    :try_end_1
    .catch Ljava/lang/RuntimeException; {:try_start_1 .. :try_end_1} :catch_2
    .catch Ljava/lang/Throwable; {:try_start_1 .. :try_end_1} :catch_3

    :try_start_2
    add-int/lit8 v0, v0, 0x3
    :try_end_2
    .catch Ljava/lang/IllegalStateException; {:try_start_2 .. :try_end_2} :catch_1
    .catch Ljava/lang/RuntimeException; {:try_start_2 .. :try_end_2} :catch_2
    .catch Ljava/lang/Throwable; {:try_start_2 .. :try_end_2} :catch_3

    :try_start_3
    div-int v0, v0, p0
    :try_end_3
    .catch Ljava/lang/ArithmeticException; {:try_start_3 .. :try_end_3} :catch_0
    .catch Ljava/lang/IllegalStateException; {:try_start_3 .. :try_end_3} :catch_1
    .catch Ljava/lang/RuntimeException; {:try_start_3 .. :try_end_3} :catch_2
    .catch Ljava/lang/Throwable; {:try_start_3 .. :try_end_3} :catch_3

    :try_start_4
    add-int/lit8 v0, v0, 0x4
    :try_end_4
    .catch Ljava/lang/IllegalStateException; {:try_start_4 .. :try_end_4} :catch_1
    .catch Ljava/lang/RuntimeException; {:try_start_4 .. :try_end_4} :catch_2
    .catch Ljava/lang/Throwable; {:try_start_4 .. :try_end_4} :catch_3

    :try_start_5
    add-int/lit8 v0, v0, 0x5
    :try_end_5
    .catch Ljava/lang/RuntimeException; {:try_start_5 .. :try_end_5} :catch_2
    .catch Ljava/lang/Throwable; {:try_start_5 .. :try_end_5} :catch_3

    :try_start_6
    add-int/lit8 v0, v0, 0x6
    :try_end_6
    .catch Ljava/lang/Throwable; {:try_start_6 .. :try_end_6} :catch_3

    return v0

    :catch_0
    move-exception v1

    const/4 v0, -0x4

    return v0

    :catch_1
    move-exception v1

    const/4 v0, -0x3

    return v0

    :catch_2
    move-exception v1

    const/4 v0, -0x2

    return v0

    :catch_3
    move-exception v1

    const/4 v0, -0x1

    return v0
.end method

.method public static endsAtPayload(I)[I
    .registers 3

    const/4 v0, 0x3

    new-array v0, v0, [I

    :try_start_0
    fill-array-data v0, :array_0

    div-int v1, p0, p0

    goto :goto_0

    nop
    :try_end_0
    .catch Ljava/lang/ArithmeticException; {:try_start_0 .. :try_end_0} :catch_0

    :array_0
    .array-data 4
        0x1
        0x2
        0x3
    .end array-data

    :goto_0
    return-object v0

    :catch_0
    move-exception v1

    const/4 v0, 0x0

    return-object v0
.end method

.method public static handlerInTry(I)I
    .registers 3

    const/4 v0, 0x0

    :try_start_0
    div-int v0, v0, p0
    :try_end_0
    .catch Ljava/lang/ArithmeticException; {:try_start_0 .. :try_end_0} :catch_0
    .catch Ljava/lang/RuntimeException; {:try_start_0 .. :try_end_0} :catch_1

    :try_start_1
    return v0

    :catch_0
    move-exception v1

    const/4 v0, 0x1

    div-int v0, v0, p0
    :try_end_1
    .catch Ljava/lang/RuntimeException; {:try_start_1 .. :try_end_1} :catch_1

    return v0

    :catch_1
    move-exception v1

    :try_start_2
    const/4 v0, 0x2

    invoke-virtual {v1}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/String;->length()I

    move-result v0
    :try_end_2
    .catch Ljava/lang/NullPointerException; {:try_start_2 .. :try_end_2} :catch_2

    return v0

    :catch_2
    move-exception v1

    const/4 v0, 0x3

    return v0
.end method

.method public static locked(Ljava/lang/Object;Ljava/lang/Runnable;)V
    .registers 3

    monitor-enter p0

    :try_start_0
    invoke-interface {p1}, Ljava/lang/Runnable;->run()V

    monitor-exit p0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    return-void

    :catchall_0
    move-exception v0

    monitor-exit p0

    throw v0
.end method

.method public static multi(Ljava/lang/Object;I)I
    .registers 4

    :try_start_0
    check-cast p0, Ljava/lang/String;

    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result v0

    div-int/2addr v0, p1
    :try_end_0
    .catch Ljava/lang/ClassCastException; {:try_start_0 .. :try_end_0} :catch_0
    .catch Ljava/lang/ArithmeticException; {:try_start_0 .. :try_end_0} :catch_1
    .catch Ljava/lang/NullPointerException; {:try_start_0 .. :try_end_0} :catch_2
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    return v0

    :catch_0
    move-exception v1

    const/4 v0, 0x1

    return v0

    :catch_1
    move-exception v1

    const/4 v0, 0x2

    return v0

    :catch_2
    move-exception v1

    const/4 v0, 0x3

    return v0

    :catchall_0
    move-exception v1

    const/4 v0, 0x4

    return v0
.end method

.method public static rethrow(Ljava/lang/Runnable;)V
    .registers 2

    :try_start_0
    invoke-interface {p0}, Ljava/lang/Runnable;->run()V
    :try_end_0
    .catch Ljava/lang/RuntimeException; {:try_start_0 .. :try_end_0} :catch_0

    return-void

    :catch_0
    :try_start_1
    move-exception v0

    invoke-virtual {v0}, Ljava/lang/Throwable;->fillInStackTrace()Ljava/lang/Throwable;

    throw v0
    :try_end_1
    .catch Ljava/lang/Error; {:try_start_1 .. :try_end_1} :catch_1

    :catch_1
    move-exception v0

    throw v0
.end method

.method public static shared(II)I
    .registers 4

    const/4 v0, 0x0

    :try_start_0
    div-int v0, p0, p1
    :try_end_0
    .catch Ljava/lang/ArithmeticException; {:try_start_0 .. :try_end_0} :catch_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    add-int/lit8 v0, v0, 0x1

    :try_start_1
    div-int v1, p1, p0

    add-int/2addr v0, v1
    :try_end_1
    .catch Ljava/lang/ArithmeticException; {:try_start_1 .. :try_end_1} :catch_0
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    return v0

    :catch_0
    move-exception v1

    const/4 v0, -0x1

    return v0

    :catchall_0
    move-exception v1

    const/4 v0, -0x2

    return v0
.end method

.method public static wholeBody(I)I
    .registers 3

    :try_start_0
    const/4 v0, 0x1

    :cond_0
    div-int v0, v0, p0

    add-int/lit8 p0, p0, -0x1

    if-gtz p0, :cond_0

    return v0
    :try_end_0
    .catch Ljava/lang/ArithmeticException; {:try_start_0 .. :try_end_0} :catch_0

    :catch_0
    move-exception v1

    const/4 v0, 0x0

    return v0
.end method
