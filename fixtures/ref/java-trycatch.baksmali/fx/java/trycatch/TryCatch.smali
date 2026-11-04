.class public Lfx/java/trycatch/TryCatch;
.super Ljava/lang/Object;
.source "TryCatch.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/trycatch/TryCatch$Res;
    }
.end annotation


# static fields
.field static counter:I


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 6
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static alwaysThrows(Ljava/lang/String;)V
    .registers 2
    .param p0, "msg"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "msg"
        }
    .end annotation

    .line 241
    new-instance v0, Ljava/lang/IllegalStateException;

    invoke-direct {v0, p0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v0
.end method

.method public static catchAll(Ljava/lang/Runnable;)I
    .registers 3
    .param p0, "r"    # Ljava/lang/Runnable;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "r"
        }
    .end annotation

    .line 138
    :try_start_0
    invoke-interface {p0}, Ljava/lang/Runnable;->run()V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 141
    nop

    .line 142
    const/4 v0, 0x0

    return v0

    .line 139
    :catchall_0
    move-exception v0

    .line 140
    .local v0, "t":Ljava/lang/Throwable;
    const/4 v1, 0x1

    return v1
.end method

.method public static checked(Lfx/java/trycatch/TryCatch$Res;)I
    .registers 2
    .param p0, "r"    # Lfx/java/trycatch/TryCatch$Res;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "r"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation

    .line 235
    invoke-virtual {p0}, Lfx/java/trycatch/TryCatch$Res;->close()V

    .line 236
    invoke-virtual {p0}, Lfx/java/trycatch/TryCatch$Res;->value()I

    move-result v0

    return v0
.end method

.method public static deep(Ljava/lang/Object;Ljava/lang/String;[I)I
    .registers 5
    .param p0, "o"    # Ljava/lang/Object;
    .param p1, "s"    # Ljava/lang/String;
    .param p2, "xs"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "o",
            "s",
            "xs"
        }
    .end annotation

    .line 281
    :try_start_0
    move-object v0, p0

    check-cast v0, Ljava/lang/String;

    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v0

    aget v0, p2, v0

    invoke-static {p1}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v1

    div-int/2addr v0, v1
    :try_end_0
    .catch Ljava/lang/ArrayIndexOutOfBoundsException; {:try_start_0 .. :try_end_0} :catch_3
    .catch Ljava/lang/ClassCastException; {:try_start_0 .. :try_end_0} :catch_2
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_1
    .catch Ljava/lang/ArithmeticException; {:try_start_0 .. :try_end_0} :catch_0

    return v0

    .line 291
    :catch_0
    move-exception v0

    .line 292
    .local v0, "e":Ljava/lang/ArithmeticException;
    const/4 v1, 0x4

    return v1

    .line 288
    .end local v0    # "e":Ljava/lang/ArithmeticException;
    :catch_1
    move-exception v0

    .line 289
    .local v0, "e":Ljava/lang/NumberFormatException;
    const/4 v1, 0x3

    return v1

    .line 285
    .end local v0    # "e":Ljava/lang/NumberFormatException;
    :catch_2
    move-exception v0

    .line 286
    .local v0, "e":Ljava/lang/ClassCastException;
    const/4 v1, 0x2

    return v1

    .line 282
    .end local v0    # "e":Ljava/lang/ClassCastException;
    :catch_3
    move-exception v0

    .line 283
    .local v0, "e":Ljava/lang/ArrayIndexOutOfBoundsException;
    const/4 v1, 0x1

    return v1
.end method

.method public static finallyAfterReturnValue([I)I
    .registers 3
    .param p0, "cell"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "cell"
        }
    .end annotation

    .line 258
    const/4 v0, 0x0

    :try_start_0
    aget v1, p0, v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 260
    aput v0, p0, v0

    .line 258
    return v1

    .line 260
    :catchall_0
    move-exception v1

    aput v0, p0, v0

    .line 261
    throw v1
.end method

.method public static finallyNoException(I)I
    .registers 2
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 59
    const/4 v0, 0x0

    .line 61
    .local v0, "r":I
    mul-int/lit8 v0, p0, 0x2

    .line 63
    add-int/lit8 v0, v0, 0x1

    .line 64
    nop

    .line 65
    return v0
.end method

.method public static finallyWithException(Ljava/lang/String;)I
    .registers 3
    .param p0, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 71
    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v0
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 75
    sget v1, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v1, v1, 0x1

    sput v1, Lfx/java/trycatch/TryCatch;->counter:I

    .line 71
    return v0

    .line 75
    :catchall_0
    move-exception v0

    sget v1, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v1, v1, 0x1

    sput v1, Lfx/java/trycatch/TryCatch;->counter:I

    .line 76
    throw v0

    .line 72
    :catch_0
    move-exception v0

    .line 73
    .local v0, "e":Ljava/lang/NumberFormatException;
    nop

    .line 75
    sget v1, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v1, v1, 0x1

    sput v1, Lfx/java/trycatch/TryCatch;->counter:I

    .line 73
    const/4 v1, -0x1

    return v1
.end method

.method public static handlerThrows(Ljava/lang/String;)I
    .registers 3
    .param p0, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 206
    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v0
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_1
    .catch Ljava/lang/UnsupportedOperationException; {:try_start_0 .. :try_end_0} :catch_0

    return v0

    .line 210
    :catch_0
    move-exception v0

    goto :goto_0

    .line 207
    :catch_1
    move-exception v0

    .line 208
    .local v0, "e":Ljava/lang/NumberFormatException;
    :try_start_1
    new-instance v1, Ljava/lang/UnsupportedOperationException;

    invoke-direct {v1, v0}, Ljava/lang/UnsupportedOperationException;-><init>(Ljava/lang/Throwable;)V

    .end local p0    # "s":Ljava/lang/String;
    throw v1
    :try_end_1
    .catch Ljava/lang/UnsupportedOperationException; {:try_start_1 .. :try_end_1} :catch_0

    .line 211
    .local v0, "e":Ljava/lang/UnsupportedOperationException;
    .restart local p0    # "s":Ljava/lang/String;
    :goto_0
    const/4 v1, -0x1

    return v1
.end method

.method public static lockedTry(Ljava/lang/Object;Ljava/lang/String;)I
    .registers 4
    .param p0, "lock"    # Ljava/lang/Object;
    .param p1, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "lock",
            "s"
        }
    .end annotation

    .line 266
    monitor-enter p0

    .line 268
    :try_start_0
    invoke-static {p1}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v0
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    :try_start_1
    monitor-exit p0

    return v0

    .line 272
    :catchall_0
    move-exception v0

    goto :goto_0

    .line 269
    :catch_0
    move-exception v0

    .line 270
    .local v0, "e":Ljava/lang/NumberFormatException;
    monitor-exit p0

    const/4 v1, 0x0

    return v1

    .line 272
    .end local v0    # "e":Ljava/lang/NumberFormatException;
    :goto_0
    monitor-exit p0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    throw v0
.end method

.method public static message(Ljava/lang/String;)Ljava/lang/String;
    .registers 4
    .param p0, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 247
    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    .line 248
    const-string v0, "ok"
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0

    return-object v0

    .line 249
    :catch_0
    move-exception v0

    .line 250
    .local v0, "e":Ljava/lang/NumberFormatException;
    invoke-virtual {v0}, Ljava/lang/NumberFormatException;->getMessage()Ljava/lang/String;

    move-result-object v1

    .line 251
    .local v1, "m":Ljava/lang/String;
    if-nez v1, :cond_0

    const-string v2, "none"

    goto :goto_0

    :cond_0
    move-object v2, v1

    :goto_0
    return-object v2
.end method

.method public static multiCatch(Ljava/lang/String;)I
    .registers 3
    .param p0, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 97
    :try_start_0
    invoke-virtual {p0}, Ljava/lang/String;->trim()Ljava/lang/String;

    move-result-object v0

    invoke-static {v0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v0
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_1
    .catch Ljava/lang/NullPointerException; {:try_start_0 .. :try_end_0} :catch_0

    return v0

    .line 98
    :catch_0
    move-exception v0

    goto :goto_0

    :catch_1
    move-exception v0

    .line 99
    .local v0, "e":Ljava/lang/RuntimeException;
    :goto_0
    invoke-virtual {v0}, Ljava/lang/RuntimeException;->getMessage()Ljava/lang/String;

    move-result-object v1

    if-nez v1, :cond_0

    const/4 v1, -0x1

    goto :goto_1

    :cond_0
    const/4 v1, -0x2

    :goto_1
    return v1
.end method

.method public static nested(Ljava/lang/String;)I
    .registers 4
    .param p0, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 45
    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v0
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_1
    .catch Ljava/lang/IllegalStateException; {:try_start_0 .. :try_end_0} :catch_0

    return v0

    .line 52
    :catch_0
    move-exception v0

    goto :goto_0

    .line 46
    :catch_1
    move-exception v0

    .line 47
    .local v0, "e":Ljava/lang/NumberFormatException;
    :try_start_1
    invoke-virtual {p0}, Ljava/lang/String;->isEmpty()Z

    move-result v1

    if-nez v1, :cond_0

    .line 50
    const/4 v1, -0x1

    return v1

    .line 48
    :cond_0
    new-instance v1, Ljava/lang/IllegalStateException;

    const-string v2, "empty"

    invoke-direct {v1, v2, v0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .end local p0    # "s":Ljava/lang/String;
    throw v1
    :try_end_1
    .catch Ljava/lang/IllegalStateException; {:try_start_1 .. :try_end_1} :catch_0

    .line 53
    .local v0, "e":Ljava/lang/IllegalStateException;
    .restart local p0    # "s":Ljava/lang/String;
    :goto_0
    const/4 v1, -0x2

    return v1
.end method

.method public static nestedFinally(Lfx/java/trycatch/TryCatch$Res;)I
    .registers 4
    .param p0, "r"    # Lfx/java/trycatch/TryCatch$Res;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "r"
        }
    .end annotation

    .line 82
    :try_start_0
    invoke-virtual {p0}, Lfx/java/trycatch/TryCatch$Res;->value()I

    move-result v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 85
    :try_start_1
    invoke-virtual {p0}, Lfx/java/trycatch/TryCatch$Res;->close()V
    :try_end_1
    .catch Ljava/io/IOException; {:try_start_1 .. :try_end_1} :catch_0
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 89
    :goto_0
    sget v1, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v1, v1, 0x1

    sput v1, Lfx/java/trycatch/TryCatch;->counter:I

    .line 90
    goto :goto_1

    .line 89
    :catchall_0
    move-exception v0

    goto :goto_2

    .line 86
    :catch_0
    move-exception v1

    .line 87
    .local v1, "e":Ljava/io/IOException;
    :try_start_2
    sget v2, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v2, v2, -0x1

    sput v2, Lfx/java/trycatch/TryCatch;->counter:I
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_0

    .end local v1    # "e":Ljava/io/IOException;
    goto :goto_0

    .line 82
    :goto_1
    return v0

    .line 89
    :goto_2
    sget v1, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v1, v1, 0x1

    sput v1, Lfx/java/trycatch/TryCatch;->counter:I

    .line 90
    throw v0

    .line 84
    :catchall_1
    move-exception v0

    .line 85
    :try_start_3
    invoke-virtual {p0}, Lfx/java/trycatch/TryCatch$Res;->close()V
    :try_end_3
    .catch Ljava/io/IOException; {:try_start_3 .. :try_end_3} :catch_1
    .catchall {:try_start_3 .. :try_end_3} :catchall_2

    .line 89
    :goto_3
    sget v1, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v1, v1, 0x1

    sput v1, Lfx/java/trycatch/TryCatch;->counter:I

    .line 90
    goto :goto_4

    .line 89
    :catchall_2
    move-exception v0

    goto :goto_5

    .line 86
    :catch_1
    move-exception v1

    .line 87
    .restart local v1    # "e":Ljava/io/IOException;
    :try_start_4
    sget v2, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v2, v2, -0x1

    sput v2, Lfx/java/trycatch/TryCatch;->counter:I
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_2

    .end local v1    # "e":Ljava/io/IOException;
    goto :goto_3

    .line 91
    :goto_4
    throw v0

    .line 89
    :goto_5
    sget v1, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v1, v1, 0x1

    sput v1, Lfx/java/trycatch/TryCatch;->counter:I

    .line 90
    throw v0
.end method

.method public static oneResource(Lfx/java/trycatch/TryCatch$Res;)I
    .registers 4
    .param p0, "r"    # Lfx/java/trycatch/TryCatch$Res;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "r"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation

    .line 217
    move-object v0, p0

    .line 218
    .local v0, "x":Lfx/java/trycatch/TryCatch$Res;
    :try_start_0
    invoke-virtual {v0}, Lfx/java/trycatch/TryCatch$Res;->value()I

    move-result v1
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 219
    if-eqz v0, :cond_0

    invoke-virtual {v0}, Lfx/java/trycatch/TryCatch$Res;->close()V

    .line 218
    :cond_0
    return v1

    .line 217
    :catchall_0
    move-exception v1

    if-eqz v0, :cond_1

    :try_start_1
    invoke-virtual {v0}, Lfx/java/trycatch/TryCatch$Res;->close()V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_1

    goto :goto_0

    :catchall_1
    move-exception v2

    invoke-virtual {v1, v2}, Ljava/lang/Throwable;->addSuppressed(Ljava/lang/Throwable;)V

    :cond_1
    :goto_0
    throw v1
.end method

.method public static ordered(Ljava/lang/Object;)I
    .registers 4
    .param p0, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 123
    :try_start_0
    move-object v0, p0

    check-cast v0, Ljava/lang/String;

    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v0

    move-object v1, p0

    check-cast v1, Ljava/lang/String;

    const/16 v2, 0x78

    invoke-virtual {v1, v2}, Ljava/lang/String;->indexOf(I)I

    move-result v1

    div-int/2addr v0, v1
    :try_end_0
    .catch Ljava/lang/ArithmeticException; {:try_start_0 .. :try_end_0} :catch_3
    .catch Ljava/lang/ClassCastException; {:try_start_0 .. :try_end_0} :catch_2
    .catch Ljava/lang/NullPointerException; {:try_start_0 .. :try_end_0} :catch_1
    .catch Ljava/lang/RuntimeException; {:try_start_0 .. :try_end_0} :catch_0

    return v0

    .line 130
    :catch_0
    move-exception v0

    .line 131
    .local v0, "e":Ljava/lang/RuntimeException;
    const/4 v1, 0x4

    return v1

    .line 128
    .end local v0    # "e":Ljava/lang/RuntimeException;
    :catch_1
    move-exception v0

    .line 129
    .local v0, "e":Ljava/lang/NullPointerException;
    const/4 v1, 0x3

    return v1

    .line 126
    .end local v0    # "e":Ljava/lang/NullPointerException;
    :catch_2
    move-exception v0

    .line 127
    .local v0, "e":Ljava/lang/ClassCastException;
    const/4 v1, 0x2

    return v1

    .line 124
    .end local v0    # "e":Ljava/lang/ClassCastException;
    :catch_3
    move-exception v0

    .line 125
    .local v0, "e":Ljava/lang/ArithmeticException;
    const/4 v1, 0x1

    return v1
.end method

.method public static rethrow(Ljava/lang/Runnable;)V
    .registers 3
    .param p0, "r"    # Ljava/lang/Runnable;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "r"
        }
    .end annotation

    .line 175
    :try_start_0
    invoke-interface {p0}, Ljava/lang/Runnable;->run()V
    :try_end_0
    .catch Ljava/lang/RuntimeException; {:try_start_0 .. :try_end_0} :catch_0

    .line 179
    nop

    .line 180
    return-void

    .line 176
    :catch_0
    move-exception v0

    .line 177
    .local v0, "e":Ljava/lang/RuntimeException;
    sget v1, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v1, v1, 0x1

    sput v1, Lfx/java/trycatch/TryCatch;->counter:I

    .line 178
    throw v0
.end method

.method public static sharedHandlers(Ljava/lang/String;Ljava/lang/String;)I
    .registers 5
    .param p0, "a"    # Ljava/lang/String;
    .param p1, "b"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .line 107
    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v0
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0

    .line 110
    .local v0, "x":I
    goto :goto_0

    .line 108
    .end local v0    # "x":I
    :catch_0
    move-exception v0

    .line 109
    .local v0, "e":Ljava/lang/NumberFormatException;
    const/4 v1, 0x0

    move v0, v1

    .line 113
    .local v0, "x":I
    :goto_0
    :try_start_1
    invoke-static {p1}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v1
    :try_end_1
    .catch Ljava/lang/NumberFormatException; {:try_start_1 .. :try_end_1} :catch_1

    .line 116
    .local v1, "y":I
    goto :goto_1

    .line 114
    .end local v1    # "y":I
    :catch_1
    move-exception v1

    .line 115
    .local v1, "e":Ljava/lang/NumberFormatException;
    const/4 v2, 0x0

    move v1, v2

    .line 117
    .local v1, "y":I
    :goto_1
    add-int v2, v0, v1

    return v2
.end method

.method public static simple(Ljava/lang/String;)I
    .registers 3
    .param p0, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 35
    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v0
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0

    return v0

    .line 36
    :catch_0
    move-exception v0

    .line 37
    .local v0, "e":Ljava/lang/NumberFormatException;
    const/4 v1, -0x1

    return v1
.end method

.method public static throwInFinally(I)I
    .registers 3
    .param p0, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 194
    const-string v0, "negative"

    const/16 v1, 0xa

    :try_start_0
    div-int/2addr v1, p0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 196
    if-ltz p0, :cond_0

    .line 194
    return v1

    .line 197
    :cond_0
    new-instance v1, Ljava/lang/IllegalArgumentException;

    invoke-direct {v1, v0}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v1

    .line 196
    :catchall_0
    move-exception v1

    if-gez p0, :cond_1

    .line 197
    new-instance v1, Ljava/lang/IllegalArgumentException;

    invoke-direct {v1, v0}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v1

    .line 199
    :cond_1
    throw v1
.end method

.method public static tryAroundLoop([I)I
    .registers 5
    .param p0, "xs"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .line 147
    const/4 v0, 0x0

    .line 149
    .local v0, "acc":I
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    :try_start_0
    array-length v2, p0

    if-ge v1, v2, :cond_0

    .line 150
    aget v2, p0, v1

    const/16 v3, 0x64

    div-int/2addr v3, v2
    :try_end_0
    .catch Ljava/lang/ArithmeticException; {:try_start_0 .. :try_end_0} :catch_0

    add-int/2addr v0, v3

    .line 149
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 154
    .end local v1    # "i":I
    :cond_0
    nop

    .line 155
    return v0

    .line 152
    :catch_0
    move-exception v1

    .line 153
    .local v1, "e":Ljava/lang/ArithmeticException;
    neg-int v2, v0

    return v2
.end method

.method public static tryInsideLoop([Ljava/lang/String;)I
    .registers 6
    .param p0, "xs"    # [Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .line 160
    const/4 v0, 0x0

    .line 161
    .local v0, "acc":I
    array-length v1, p0

    const/4 v2, 0x0

    :goto_0
    if-ge v2, v1, :cond_0

    aget-object v3, p0, v2

    .line 163
    .local v3, "s":Ljava/lang/String;
    :try_start_0
    invoke-static {v3}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v4
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0

    add-int/2addr v0, v4

    .line 166
    nop

    .line 167
    add-int/lit8 v0, v0, 0x1

    goto :goto_1

    .line 164
    :catch_0
    move-exception v4

    .line 165
    .local v4, "e":Ljava/lang/NumberFormatException;
    nop

    .line 161
    .end local v3    # "s":Ljava/lang/String;
    .end local v4    # "e":Ljava/lang/NumberFormatException;
    :goto_1
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 169
    :cond_0
    return v0
.end method

.method public static twoResources(Lfx/java/trycatch/TryCatch$Res;Lfx/java/trycatch/TryCatch$Res;)I
    .registers 6
    .param p0, "a"    # Lfx/java/trycatch/TryCatch$Res;
    .param p1, "b"    # Lfx/java/trycatch/TryCatch$Res;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .line 224
    move-object v0, p0

    .local v0, "x":Lfx/java/trycatch/TryCatch$Res;
    move-object v1, p1

    .line 225
    .local v1, "y":Lfx/java/trycatch/TryCatch$Res;
    :try_start_0
    invoke-virtual {v0}, Lfx/java/trycatch/TryCatch$Res;->value()I

    move-result v2

    invoke-virtual {v1}, Lfx/java/trycatch/TryCatch$Res;->value()I

    move-result v3
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    add-int/2addr v2, v3

    .line 226
    if-eqz v1, :cond_0

    :try_start_1
    invoke-virtual {v1}, Lfx/java/trycatch/TryCatch$Res;->close()V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_3

    :cond_0
    if-eqz v0, :cond_1

    :try_start_2
    invoke-virtual {v0}, Lfx/java/trycatch/TryCatch$Res;->close()V
    :try_end_2
    .catch Ljava/io/IOException; {:try_start_2 .. :try_end_2} :catch_0
    .catchall {:try_start_2 .. :try_end_2} :catchall_0

    goto :goto_0

    .line 229
    .end local v0    # "x":Lfx/java/trycatch/TryCatch$Res;
    .end local v1    # "y":Lfx/java/trycatch/TryCatch$Res;
    :catchall_0
    move-exception v0

    goto :goto_3

    .line 226
    :catch_0
    move-exception v0

    goto :goto_4

    .line 229
    .restart local v0    # "x":Lfx/java/trycatch/TryCatch$Res;
    .restart local v1    # "y":Lfx/java/trycatch/TryCatch$Res;
    :cond_1
    :goto_0
    sget v3, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v3, v3, 0x1

    sput v3, Lfx/java/trycatch/TryCatch;->counter:I

    .line 225
    return v2

    .line 224
    :catchall_1
    move-exception v2

    if-eqz v1, :cond_2

    :try_start_3
    invoke-virtual {v1}, Lfx/java/trycatch/TryCatch$Res;->close()V
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_2

    goto :goto_1

    :catchall_2
    move-exception v3

    :try_start_4
    invoke-virtual {v2, v3}, Ljava/lang/Throwable;->addSuppressed(Ljava/lang/Throwable;)V

    .end local v0    # "x":Lfx/java/trycatch/TryCatch$Res;
    .end local p0    # "a":Lfx/java/trycatch/TryCatch$Res;
    .end local p1    # "b":Lfx/java/trycatch/TryCatch$Res;
    :cond_2
    :goto_1
    throw v2
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_3

    .end local v1    # "y":Lfx/java/trycatch/TryCatch$Res;
    .restart local v0    # "x":Lfx/java/trycatch/TryCatch$Res;
    .restart local p0    # "a":Lfx/java/trycatch/TryCatch$Res;
    .restart local p1    # "b":Lfx/java/trycatch/TryCatch$Res;
    :catchall_3
    move-exception v1

    if-eqz v0, :cond_3

    :try_start_5
    invoke-virtual {v0}, Lfx/java/trycatch/TryCatch$Res;->close()V
    :try_end_5
    .catchall {:try_start_5 .. :try_end_5} :catchall_4

    goto :goto_2

    :catchall_4
    move-exception v2

    :try_start_6
    invoke-virtual {v1, v2}, Ljava/lang/Throwable;->addSuppressed(Ljava/lang/Throwable;)V

    .end local p0    # "a":Lfx/java/trycatch/TryCatch$Res;
    .end local p1    # "b":Lfx/java/trycatch/TryCatch$Res;
    :cond_3
    :goto_2
    throw v1
    :try_end_6
    .catch Ljava/io/IOException; {:try_start_6 .. :try_end_6} :catch_0
    .catchall {:try_start_6 .. :try_end_6} :catchall_0

    .line 229
    .end local v0    # "x":Lfx/java/trycatch/TryCatch$Res;
    .restart local p0    # "a":Lfx/java/trycatch/TryCatch$Res;
    .restart local p1    # "b":Lfx/java/trycatch/TryCatch$Res;
    :goto_3
    sget v1, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v1, v1, 0x1

    sput v1, Lfx/java/trycatch/TryCatch;->counter:I

    .line 230
    throw v0

    .line 227
    .local v0, "e":Ljava/io/IOException;
    :goto_4
    nop

    .line 229
    sget v1, Lfx/java/trycatch/TryCatch;->counter:I

    add-int/lit8 v1, v1, 0x1

    sput v1, Lfx/java/trycatch/TryCatch;->counter:I

    .line 227
    const/4 v1, -0x1

    return v1
.end method

.method public static wrap(Ljava/lang/String;)I
    .registers 5
    .param p0, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 185
    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v0
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0

    return v0

    .line 186
    :catch_0
    move-exception v0

    .line 187
    .local v0, "e":Ljava/lang/NumberFormatException;
    new-instance v1, Ljava/lang/IllegalArgumentException;

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "bad: "

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v2

    invoke-direct {v1, v2, v0}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    throw v1
.end method
