.class public Ltt/Tries;
.super Ljava/lang/Object;
.source "Tries.java"

# Shapes of the try tidy passes (docs/DECOMPILE.md §8.1): obfuscator-style handlers of a
# checked class around code that cannot throw it, one try range per instruction, and the
# arithmetic signs of a product. Hand-written, modelled on AliCrackme_1's k2015.a1.Check.

.field public static t:Ljava/lang/Throwable;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# One try range per instruction, every one with the same InvocationTargetException handler:
# the ranges without a call lose their catch, the others merge.
.method public static perInstruction(I)I
    .registers 7
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Throwable;
        }
    .end annotation

    const/4 v0, 0x4

    :try_start_0
    new-array v0, v0, [I
    :try_end_0
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_0 .. :try_end_0} :catch_0

    const/4 v1, 0x0
    aput p0, v0, v1

    :try_start_1
    invoke-static {p0}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v2
    :try_end_1
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_1 .. :try_end_1} :catch_0

    :try_start_2
    mul-int/lit8 v3, p0, 0x3
    :try_end_2
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_2 .. :try_end_2} :catch_0

    :try_start_3
    invoke-virtual {v2}, Ljava/lang/String;->length()I
    move-result v1
    :try_end_3
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_3 .. :try_end_3} :catch_0

    add-int/2addr v1, v3
    const/4 v4, 0x1
    aput v1, v0, v4

    :try_start_4
    aget v1, v0, v4
    :try_end_4
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_4 .. :try_end_4} :catch_0

    return v1

    :catch_0
    move-exception v5
    invoke-virtual {v5}, Ljava/lang/reflect/InvocationTargetException;->getTargetException()Ljava/lang/Throwable;
    move-result-object v5
    throw v5
.end method

# Calls separated by arithmetic: one merged try statement; the value computed between the
# first two calls and read after the last keeps its declaration before the merged statement.
.method public static merged(Ljava/lang/String;)I
    .registers 6
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Throwable;
        }
    .end annotation

    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I
    move-result v0
    :try_end_0
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_0 .. :try_end_0} :catch_0

    add-int/lit8 v1, v0, 0x5

    :try_start_1
    invoke-static {v1}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v2
    :try_end_1
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_1 .. :try_end_1} :catch_0

    :try_start_2
    invoke-virtual {v2}, Ljava/lang/String;->hashCode()I
    move-result v3
    :try_end_2
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_2 .. :try_end_2} :catch_0

    add-int/2addr v3, v1
    return v3

    :catch_0
    move-exception v4
    invoke-virtual {v4}, Ljava/lang/reflect/InvocationTargetException;->getTargetException()Ljava/lang/Throwable;
    move-result-object v4
    throw v4
.end method

# A handler of the program's checked class around a division (which throws only an
# ArithmeticException) and an array read: removed.
.method public static oopsDead(I)I
    .registers 4

    const/4 v0, 0x2
    new-array v1, v0, [I

    :try_start_0
    div-int v0, v0, p0
    aget v2, v1, v0
    :try_end_0
    .catch Ltt/Oops; {:try_start_0 .. :try_end_0} :catch_0

    add-int/2addr v0, v2
    return v0

    :catch_0
    move-exception v1
    const/4 v0, -0x1
    return v0
.end method

# An IOException handler around an array creation: removed, and the declaration the
# structurer put before the try joins the creation.
.method public static joinDead(I)I
    .registers 5

    const/4 v0, 0x3

    :try_start_0
    new-array v1, v0, [I
    :try_end_0
    .catch Ljava/io/IOException; {:try_start_0 .. :try_end_0} :catch_0

    const/4 v2, 0x0
    aput p0, v1, v2
    aget v2, v1, v2
    array-length v3, v1
    add-int/2addr v2, v3
    return v2

    :catch_0
    move-exception v3
    const/4 v2, 0x0
    return v2
.end method

# Handlers of unchecked classes, and of Throwable, around divisions: kept.
.method public static keptCatches(I)I
    .registers 4

    const/16 v0, 0x40

    :try_start_0
    div-int v0, v0, p0
    :try_end_0
    .catch Ljava/lang/Exception; {:try_start_0 .. :try_end_0} :catch_0

    :try_start_1
    rem-int v0, v0, p0
    :try_end_1
    .catch Ljava/lang/RuntimeException; {:try_start_1 .. :try_end_1} :catch_1

    add-int/lit8 v0, v0, 0x9

    :try_start_2
    div-int v0, v0, p0
    :try_end_2
    .catch Ljava/lang/Throwable; {:try_start_2 .. :try_end_2} :catch_2

    add-int/lit8 v0, v0, 0xb

    :try_start_3
    rem-int v0, v0, p0
    :try_end_3
    .catch Ltt/Unchecked; {:try_start_3 .. :try_end_3} :catch_3

    return v0

    :catch_0
    move-exception v1
    const/4 v0, -0x1
    return v0

    :catch_1
    move-exception v1
    const/4 v0, -0x2
    return v0

    :catch_2
    move-exception v1
    const/4 v0, -0x3
    return v0

    :catch_3
    move-exception v1
    const/4 v0, -0x4
    return v0
.end method

# An IOException handler around a call (which may throw anything): kept.
.method public static callKept(Ljava/lang/String;)I
    .registers 3

    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I
    move-result v0
    :try_end_0
    .catch Ljava/io/IOException; {:try_start_0 .. :try_end_0} :catch_0

    return v0

    :catch_0
    move-exception v1
    const/4 v0, -0x1
    return v0
.end method

# An IOException handler around a throw of a Throwable (which may be an IOException): kept.
.method public static throwKept(I)I
    .registers 3
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Throwable;
        }
    .end annotation

    sget-object v0, Ltt/Tries;->t:Ljava/lang/Throwable;
    if-eqz p0, :cond_0

    :try_start_0
    throw v0
    :try_end_0
    .catch Ljava/io/IOException; {:try_start_0 .. :try_end_0} :catch_0

    :cond_0
    return p0

    :catch_0
    move-exception v1
    const/4 v0, -0x1
    return v0
.end method

# An IOException handler around a throw of a null cast to IOException, which throws a
# NullPointerException: kept, since javac counts `throw (IOException) null` as throwing an
# IOException (JLS 11.2.2) and the method declares nothing.
.method public static nullThrow(I)I
    .registers 3

    :try_start_0
    if-eqz p0, :cond_0
    const/4 v0, 0x0
    check-cast v0, Ljava/io/IOException;
    throw v0

    :cond_0
    div-int/lit8 v1, p0, 0x3
    :try_end_0
    .catch Ljava/io/IOException; {:try_start_0 .. :try_end_0} :catch_0

    return v1

    :catch_0
    move-exception v0
    const/4 v1, -0x1
    return v1
.end method

# Adjacent try ranges of one InvocationTargetException class but different handlers: kept
# apart.
.method public static differentHandlers(Ljava/lang/String;)I
    .registers 5
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Throwable;
        }
    .end annotation

    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I
    move-result v0
    :try_end_0
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_0 .. :try_end_0} :catch_0

    add-int/lit8 v0, v0, 0x1

    :try_start_1
    invoke-virtual {p0}, Ljava/lang/String;->length()I
    move-result v1
    :try_end_1
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start_1 .. :try_end_1} :catch_1

    add-int/2addr v0, v1
    return v0

    :catch_0
    move-exception v2
    invoke-virtual {v2}, Ljava/lang/reflect/InvocationTargetException;->getTargetException()Ljava/lang/Throwable;
    move-result-object v2
    throw v2

    :catch_1
    move-exception v2
    throw v2
.end method

# Adjacent try ranges whose handlers complete normally: kept apart.
.method public static normalHandlers(Ljava/lang/String;)I
    .registers 5

    const/4 v0, 0x0

    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I
    move-result v0
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0

    :goto_0
    const/4 v1, 0x0

    :try_start_1
    invoke-virtual {p0}, Ljava/lang/String;->length()I
    move-result v1
    :try_end_1
    .catch Ljava/lang/NullPointerException; {:try_start_1 .. :try_end_1} :catch_1

    :goto_1
    add-int/2addr v0, v1
    return v0

    :catch_0
    move-exception v2
    const/4 v0, -0x1
    goto :goto_0

    :catch_1
    move-exception v2
    const/4 v1, -0x2
    goto :goto_1
.end method

# Two Exception handlers that return: the try statements merge only across inert code.
.method public static uncheckedRuns(Ljava/lang/String;)I
    .registers 5

    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I
    move-result v0
    :try_end_0
    .catch Ljava/lang/Exception; {:try_start_0 .. :try_end_0} :catch_0

    const/16 v1, 0x10

    :try_start_1
    invoke-virtual {p0}, Ljava/lang/String;->length()I
    move-result v2
    :try_end_1
    .catch Ljava/lang/Exception; {:try_start_1 .. :try_end_1} :catch_0

    div-int v1, v1, v2

    :try_start_2
    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I
    move-result v2
    :try_end_2
    .catch Ljava/lang/Exception; {:try_start_2 .. :try_end_2} :catch_0

    add-int/2addr v0, v1
    add-int/2addr v0, v2
    return v0

    :catch_0
    move-exception v3
    const/4 v0, -0x1
    return v0
.end method

# x + -k * y and x - -k * y lose their signs; an int product added to a long keeps its own.
.method public static signs(IJ)J
    .registers 9

    const/4 v0, -0x3
    mul-int v0, v0, p0
    add-int v0, p0, v0
    int-to-long v2, v0
    const-wide/16 v4, -0x5
    mul-long v4, v4, p1
    sub-long v4, p1, v4
    add-long/2addr v2, v4
    const/4 v0, -0x7
    div-int v0, v0, p0
    sub-int v0, p0, v0
    int-to-long v0, v0
    add-long/2addr v2, v0
    return-wide v2
.end method

.method public static signsWide(IJ)J
    .registers 6

    const/4 v0, -0x2
    mul-int v0, v0, p0
    int-to-long v0, v0
    add-long v0, p1, v0
    return-wide v0
.end method
