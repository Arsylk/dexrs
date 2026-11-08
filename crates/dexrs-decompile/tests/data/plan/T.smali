# Throws: a declared exception, a caller without Throws, precise rethrows, an override
# that may not declare what it raises.
.class public Lt/T;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static io()V
    .registers 1
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation
    new-instance v0, Ljava/io/IOException;
    invoke-direct {v0}, Ljava/io/IOException;-><init>()V
    throw v0
.end method

.method public static callsIo()V
    .registers 0
    invoke-static {}, Lt/T;->io()V
    return-void
.end method

# catch (Exception e) { throw e; } around io(): rethrows IOException only.
.method public static rethrow()V
    .registers 1
    :start
    invoke-static {}, Lt/T;->io()V
    :end
    .catch Ljava/lang/Exception; {:start .. :end} :handler
    return-void
    :handler
    move-exception v0
    throw v0
.end method

# catch (IOException e) { } catch (Exception e) { throw e; }: the rethrow raises nothing.
.method public static caughtFirst()V
    .registers 1
    :start
    invoke-static {}, Lt/T;->io()V
    :end
    .catch Ljava/io/IOException; {:start .. :end} :io
    .catch Ljava/lang/Exception; {:start .. :end} :handler
    return-void
    :io
    move-exception v0
    return-void
    :handler
    move-exception v0
    throw v0
.end method

# throw new Exception(): Exception itself.
.method public static plain()V
    .registers 1
    new-instance v0, Ljava/lang/Exception;
    invoke-direct {v0}, Ljava/lang/Exception;-><init>()V
    throw v0
.end method

# Runnable.run declares nothing: IOException is undeclarable.
.method public run()V
    .registers 1
    invoke-static {}, Lt/T;->io()V
    return-void
.end method

# throw null: NullPointerException, nothing checked.
.method public static throwNull()V
    .registers 1
    const/4 v0, 0x0
    throw v0
.end method

.method public static callsThrowNull()V
    .registers 0
    invoke-static {}, Lt/T;->throwNull()V
    return-void
.end method

# Two catch (Throwable) handlers whose values meet in one variable that is thrown: a
# variable of type Throwable, not a catch parameter, so no precise rethrow.
.method public static merged(Z)V
    .registers 2
    if-eqz p0, :second
    :try1_start
    invoke-static {}, Lt/T;->io()V
    :try1_end
    .catch Ljava/lang/Throwable; {:try1_start .. :try1_end} :h1
    return-void
    :h1
    move-exception v0
    goto :merge
    :second
    :try2_start
    invoke-static {}, Lt/T;->io()V
    :try2_end
    .catch Ljava/lang/Throwable; {:try2_start .. :try2_end} :h2
    return-void
    :h2
    move-exception v0
    :merge
    throw v0
.end method

# Object.clone() called on an array, as Kotlin's enum values() does: an array's clone()
# declares nothing.
.method public static arrayClone([I)Ljava/lang/Object;
    .registers 2
    invoke-virtual {p0}, Ljava/lang/Object;->clone()Ljava/lang/Object;
    move-result-object v0
    return-object v0
.end method
