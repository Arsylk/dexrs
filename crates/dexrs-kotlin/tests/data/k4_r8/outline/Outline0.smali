.class public final synthetic Lfx/r8test/O$$ExternalSyntheticOutline0;
.super Ljava/lang/Object;

# Positive 1: straight-line arithmetic on parameters (p0 + p1) * 31
.method public static m0(II)I
    .registers 3
    add-int/2addr p0, p1
    mul-int/lit8 p0, p0, 0x1f
    return p0
.end method

# Positive 2: straight-line StringBuilder creation + appends + toString
.method public static m1(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 4
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, ":"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# Positive 3: straight-line throw helper
.method public static m2(Ljava/lang/String;)V
    .registers 2
    new-instance v0, Ljava/lang/IllegalStateException;
    invoke-direct {v0, p0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V
    throw v0
.end method

# Negative 1: body has control flow (branch)
.method public static m3(I)I
    .registers 2
    if-lez p0, :neg
    return p0
    :neg
    neg-int p0, p0
    return p0
.end method

# Negative 2: body has monitor
.method public static m4(Ljava/lang/Object;)I
    .registers 2
    monitor-enter p0
    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I
    move-result v0
    monitor-exit p0
    return v0
.end method

# Negative 3: body has exception handler
.method public static m5(Ljava/lang/String;)I
    .registers 2
    :try_start
    invoke-virtual {p0}, Ljava/lang/String;->length()I
    move-result v0
    :try_end
    .catch Ljava/lang/RuntimeException; {:try_start .. :try_end} :catch_0
    return v0
    :catch_0
    const/4 v0, -0x1
    return v0
.end method

# Negative 4: reads static field (non-parameter state)
.method public static m6(I)I
    .registers 2
    sget v0, Lfx/r8test/State;->G:I
    add-int/2addr p0, v0
    return p0
.end method

# Positive 4: reorders and reuses parameters: (p1 - p0) + (p0 * 3)
.method public static m7(II)I
    .registers 4
    sub-int v0, p1, p0
    mul-int/lit8 v1, p0, 0x3
    add-int/2addr v0, v1
    return v0
.end method
