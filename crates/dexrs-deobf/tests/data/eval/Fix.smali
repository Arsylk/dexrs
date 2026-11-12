# Shapes of the reviewed findings of the evaluator, each with its test in tests/eval.rs.
.class public Lt/Fix;
.super Ljava/lang/Object;

# A Class value is a java.lang.reflect.Type.
.method public static classIsType()Z
    .registers 2
    const-class v0, Ljava/lang/String;
    instance-of v0, v0, Ljava/lang/reflect/Type;
    return v0
.end method

# Whether a Class value is a Runnable needs the framework hierarchy: refused.
.method public static classIsRunnable()Z
    .registers 2
    const-class v0, Ljava/lang/String;
    instance-of v0, v0, Ljava/lang/Runnable;
    return v0
.end method

# Writes through one parameter and reads through the other.
.method public static alias([B[B)B
    .registers 4
    const/4 v0, 5
    const/4 v1, 0
    aput-byte v0, p0, v1
    aget-byte v0, p1, v1
    return v0
.end method

# Whether the two parameters are one array.
.method public static same([B[B)Z
    .registers 3
    if-ne p0, p1, :no
    const/4 v0, 1
    return v0
    :no
    const/4 v0, 0
    return v0
.end method

# n levels of arrays, each holding the level below twice: a DAG of n + 1 arrays.
.method public static dag(I)[Ljava/lang/Object;
    .registers 4
    const/4 v0, 0
    new-array v0, v0, [Ljava/lang/Object;
    :top
    if-lez p0, :end
    const/4 v1, 2
    new-array v1, v1, [Ljava/lang/Object;
    const/4 v2, 0
    aput-object v0, v1, v2
    const/4 v2, 1
    aput-object v0, v1, v2
    move-object v0, v1
    add-int/lit8 p0, p0, -1
    goto :top
    :end
    return-object v0
.end method

# n levels of arrays, each holding the level below and a fresh empty array: a tree.
.method public static tree(I)[Ljava/lang/Object;
    .registers 5
    const/4 v0, 0
    new-array v0, v0, [Ljava/lang/Object;
    :top
    if-lez p0, :end
    const/4 v1, 2
    new-array v1, v1, [Ljava/lang/Object;
    const/4 v2, 0
    aput-object v0, v1, v2
    const/4 v2, 0
    new-array v3, v2, [Ljava/lang/Object;
    const/4 v2, 1
    aput-object v3, v1, v2
    move-object v0, v1
    add-int/lit8 p0, p0, -1
    goto :top
    :end
    return-object v0
.end method

# The static table Tab.KEY wrapped in n levels of one-element arrays.
.method public static wrap(I)Ljava/lang/Object;
    .registers 4
    sget-object v0, Lt/Tab;->KEY:[B
    :top
    if-lez p0, :end
    const/4 v1, 1
    new-array v1, v1, [Ljava/lang/Object;
    const/4 v2, 0
    aput-object v0, v1, v2
    move-object v0, v1
    add-int/lit8 p0, p0, -1
    goto :top
    :end
    return-object v0
.end method

# Copies three bytes into its argument with System.arraycopy.
.method public static copyInto([B)I
    .registers 7
    const/4 v0, 3
    new-array v0, v0, [B
    fill-array-data v0, :data
    const/4 v1, 0
    const/4 v2, 3
    invoke-static {v0, v1, p0, v1, v2}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V
    return v1
    :data
    .array-data 1
        0x7t
        0x8t
        0x9t
    .end array-data
.end method

.method public static useS([Ljava/lang/String;)V
    .registers 1
    return-void
.end method

.method public static useB([B)V
    .registers 1
    return-void
.end method

.method public static useO([Ljava/lang/Object;)V
    .registers 1
    return-void
.end method

# Stores "x" and then null into one slot.
.method public static nullOverwrite()V
    .registers 4
    const/4 v0, 1
    new-array v0, v0, [Ljava/lang/String;
    const/4 v1, 0
    const-string v2, "x"
    aput-object v2, v0, v1
    const/4 v3, 0
    aput-object v3, v0, v1
    invoke-static {v0}, Lt/Fix;->useS([Ljava/lang/String;)V
    return-void
.end method

# MessageDigest.digest(buf, off, len) writes the digest into buf.
.method public static digestOut()V
    .registers 5
    const/16 v0, 0x20
    new-array v0, v0, [B
    const-string v1, "SHA-256"
    invoke-static {v1}, Ljava/security/MessageDigest;->getInstance(Ljava/lang/String;)Ljava/security/MessageDigest;
    move-result-object v1
    const/4 v2, 0
    const/16 v3, 0x20
    invoke-virtual {v1, v0, v2, v3}, Ljava/security/MessageDigest;->digest([BII)I
    invoke-static {v0}, Lt/Fix;->useB([B)V
    return-void
.end method

# Base64.Decoder.decode(src, dst) reads src and writes dst.
.method public static decodeOut()V
    .registers 4
    const/4 v0, 4
    new-array v0, v0, [B
    const/4 v1, 3
    new-array v1, v1, [B
    invoke-static {}, Ljava/util/Base64;->getDecoder()Ljava/util/Base64$Decoder;
    move-result-object v2
    invoke-virtual {v2, v0, v1}, Ljava/util/Base64$Decoder;->decode([B[B)I
    invoke-static {v0}, Lt/Fix;->useB([B)V
    invoke-static {v1}, Lt/Fix;->useB([B)V
    return-void
.end method

# The store may throw into a handler that completes normally and falls through to the
# join: the store does not dominate the join through its normal completion.
.method public static tryJoin()V
    .registers 4
    const/4 v0, 1
    new-array v0, v0, [Ljava/lang/Object;
    const/4 v1, 0
    const-string v2, "x"
    :try_start
    aput-object v2, v0, v1
    :try_end
    .catch Ljava/lang/ArrayStoreException; {:try_start .. :try_end} :handler
    :join
    invoke-static {v0}, Lt/Fix;->useO([Ljava/lang/Object;)V
    return-void
    :handler
    move-exception v3
    goto :join
.end method

# The same store whose handler returns: the store dominates the call through its normal
# completion.
.method public static tryReturn()V
    .registers 4
    const/4 v0, 1
    new-array v0, v0, [Ljava/lang/Object;
    const/4 v1, 0
    const-string v2, "x"
    :try_start
    aput-object v2, v0, v1
    :try_end
    .catch Ljava/lang/ArrayStoreException; {:try_start .. :try_end} :handler
    invoke-static {v0}, Lt/Fix;->useO([Ljava/lang/Object;)V
    return-void
    :handler
    move-exception v3
    return-void
.end method

# Calls a helper (whose lift the test's lifter fails) and returns its argument.
.method public static callsHelper(I)I
    .registers 1
    invoke-static {}, Lt/Fix;->helper()V
    return p0
.end method

.method public static helper()V
    .registers 0
    return-void
.end method

# Math.floorMod(Integer.MIN_VALUE, -1) is 0 (and does not crash the evaluator).
.method public static floorModMin()I
    .registers 2
    const/high16 v0, -0x80000000
    const/4 v1, -1
    invoke-static {v0, v1}, Ljava/lang/Math;->floorMod(II)I
    move-result v0
    return v0
.end method

# Arrays.deepEquals of two self-referential arrays: the original overflows its stack.
.method public static selfDeepEquals()Z
    .registers 4
    const/4 v0, 1
    new-array v1, v0, [Ljava/lang/Object;
    new-array v2, v0, [Ljava/lang/Object;
    const/4 v0, 0
    aput-object v1, v1, v0
    aput-object v2, v2, v0
    invoke-static {v1, v2}, Ljava/util/Arrays;->deepEquals([Ljava/lang/Object;[Ljava/lang/Object;)Z
    move-result v0
    return v0
.end method

# n appends of one char to a builder.
.method public static appends(I)Ljava/lang/String;
    .registers 4
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const/16 v1, 0x61
    :top
    if-lez p0, :end
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;
    add-int/lit8 p0, p0, -1
    goto :top
    :end
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# n aputs of constants into one int[] in one block, then a call: the caller shape of a
# string table.
.method public static table()V
    .registers 4
    const/16 v0, 0x8
    new-array v0, v0, [I
    const/4 v1, 0
    const/4 v2, 1
    aput v2, v0, v1
    const/4 v1, 1
    aput v2, v0, v1
    const/4 v1, 2
    aput v2, v0, v1
    const/4 v1, 3
    aput v2, v0, v1
    invoke-static {v0}, Lt/Fix;->useI([I)V
    return-void
.end method

.method public static useI([I)V
    .registers 1
    return-void
.end method
