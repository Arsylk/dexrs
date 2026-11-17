.class public final Lr/O;
.super Ljava/lang/Object;
.source "O.java"

.field private static n:I

# DEOBF §10.1: out-param writers.
.method public static w(I[Ljava/lang/Object;)V
    .registers 4
    invoke-static {p0}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v0
    const/4 v1, 0x0
    aput-object v0, p1, v1
    return-void
.end method

.method public static two([Ljava/lang/Object;[I)V
    .registers 5
    const-string v0, "a"
    const/4 v1, 0x0
    aput-object v0, p0, v1
    const/4 v2, 0x1
    aput v2, p1, v1
    return-void
.end method

.method public static scratch([Ljava/lang/Object;)V
    .registers 3
    new-instance v0, Ljava/lang/Object;
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V
    const/4 v1, 0x0
    aput-object v0, p0, v1
    return-void
.end method

.method public static alias([Ljava/lang/Object;[Ljava/lang/Object;)V
    .registers 3
    const/4 v0, 0x0
    aput-object p1, p0, v0
    return-void
.end method

.method public static fresh([Ljava/lang/Object;)V
    .registers 4
    const/4 v0, 0x2
    new-array v0, v0, [I
    const/4 v1, 0x0
    const/4 v2, 0x7
    aput v2, v0, v1
    aput-object v0, p0, v1
    const-string v0, "s"
    const/4 v1, 0x1
    aput-object v0, p0, v1
    return-void
.end method

.method public static none([Ljava/lang/Object;)V
    .registers 1
    return-void
.end method

# A writer that also counts in a static: the store refuses the evaluation (§5.3), so the call
# is never proven to store nothing but into out.
.method public static counted([Ljava/lang/Object;)V
    .registers 3
    sget v0, Lr/O;->n:I
    add-int/lit8 v0, v0, 0x1
    sput v0, Lr/O;->n:I
    const-string v0, "c"
    const/4 v1, 0x0
    aput-object v0, p0, v1
    return-void
.end method

# Aliasing (§6.4 for arrays): one array in two slots, an array nested in another slot's, an
# array also stored into another argument or returned. None of them may become a literal of
# its own; the string beside them still does.
.method public static same([Ljava/lang/Object;)V
    .registers 4
    const/4 v0, 0x2
    new-array v0, v0, [I
    const/4 v1, 0x0
    aput-object v0, p0, v1
    const/4 v1, 0x1
    aput-object v0, p0, v1
    const-string v2, "s"
    const/4 v1, 0x2
    aput-object v2, p0, v1
    return-void
.end method

.method public static nested([Ljava/lang/Object;)V
    .registers 5
    const/4 v0, 0x1
    new-array v1, v0, [I
    new-array v2, v0, [Ljava/lang/Object;
    const/4 v3, 0x0
    aput-object v1, v2, v3
    aput-object v2, p0, v3
    aput-object v1, p0, v0
    return-void
.end method

.method public static leak([Ljava/lang/Object;[Ljava/lang/Object;)V
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [I
    const/4 v1, 0x0
    aput-object v0, p1, v1
    aput-object v0, p0, v1
    return-void
.end method

.method public static ret([Ljava/lang/Object;)[I
    .registers 3
    const/4 v0, 0x1
    new-array v0, v0, [I
    const/4 v1, 0x0
    aput-object v0, p0, v1
    return-object v0
.end method

# A hostile writer: `a = new Object[m + 1]` holds m fresh arrays and `out` itself, and every
# slot of `out` gets `a`. Reading `out` back must cost fuel linear in m and out.length.
.method public static hostile(I[Ljava/lang/Object;)V
    .registers 7
    add-int/lit8 v0, p0, 0x1
    new-array v0, v0, [Ljava/lang/Object;
    const/4 v1, 0x0
    :fill
    if-ge v1, p0, :filled
    const/4 v2, 0x0
    new-array v2, v2, [I
    aput-object v2, v0, v1
    add-int/lit8 v1, v1, 0x1
    goto :fill
    :filled
    aput-object p1, v0, p0
    array-length v3, p1
    const/4 v1, 0x0
    :store
    if-ge v1, v3, :done
    aput-object v0, p1, v1
    add-int/lit8 v1, v1, 0x1
    goto :store
    :done
    return-void
.end method
