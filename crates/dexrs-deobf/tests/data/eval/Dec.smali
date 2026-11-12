.class public Lt/Dec;
.super Ljava/lang/Object;

# XOR-decodes a fill-array-data table with key k into a string (the classic decoder).
.method public static xor(I)Ljava/lang/String;
    .registers 6
    const/4 v0, 5
    new-array v0, v0, [C
    fill-array-data v0, :table
    const/4 v1, 0
    :loop
    array-length v2, v0
    if-ge v1, v2, :done
    aget-char v3, v0, v1
    xor-int/2addr v3, p0
    int-to-char v3, v3
    aput-char v3, v0, v1
    add-int/lit8 v1, v1, 1
    goto :loop
    :done
    new-instance v4, Ljava/lang/String;
    invoke-direct {v4, v0}, Ljava/lang/String;-><init>([C)V
    return-object v4
    :table
    .array-data 2
        0x6f
        0x62
        0x6b
        0x6b
        0x68
    .end array-data
.end method

# A StringBuilder chain.
.method public static sb(I)Ljava/lang/String;
    .registers 3
    new-instance v0, Ljava/lang/StringBuilder;
    const-string v1, "id="
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    move-result-object v0
    const/16 v1, 0x21
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# Ignores its object argument.
.method public static useArg(Ljava/lang/Object;I)I
    .registers 3
    mul-int/lit8 v0, p1, 2
    return v0
.end method

# Calls a final class's method on its argument: the opaque receiver is used.
.method public static recv(Lt/Key;I)I
    .registers 3
    invoke-virtual {p0, p1}, Lt/Key;->d(I)I
    move-result v0
    return v0
.end method

# Calls an overridable method on its argument: refused.
.method public static recvOpen(Lt/Base;)I
    .registers 2
    invoke-virtual {p0}, Lt/Base;->code()I
    move-result v0
    return v0
.end method

# Loops n times.
.method public static loop(I)I
    .registers 3
    const/4 v0, 0
    :top
    if-ge v0, p0, :end
    add-int/lit8 v0, v0, 1
    goto :top
    :end
    return v0
.end method

# Recurses n deep.
.method public static deep(I)I
    .registers 2
    if-nez p0, :rec
    const/4 v0, 0
    return v0
    :rec
    add-int/lit8 v0, p0, -1
    invoke-static {v0}, Lt/Dec;->deep(I)I
    move-result v0
    add-int/lit8 v0, v0, 1
    return v0
.end method

# Reads a static of another class.
.method public static readStatic()I
    .registers 2
    sget v0, Lt/Tab;->V:I
    sget-object v1, Lt/Tab;->KEY:[B
    array-length v1, v1
    add-int/2addr v0, v1
    return v0
.end method

# Builds a scratch object and decodes through it.
.method public static scratch()Ljava/lang/String;
    .registers 3
    new-instance v0, Lt/Rc;
    const/16 v1, 0x7
    invoke-direct {v0, v1}, Lt/Rc;-><init>(I)V
    const-string v1, "ofkk"
    invoke-virtual {v0, v1}, Lt/Rc;->dec(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# Dereferences null: the original throws.
.method public static npe()I
    .registers 2
    const/4 v0, 0
    invoke-virtual {v0}, Ljava/lang/String;->length()I
    move-result v0
    return v0
.end method

# Writes its argument array in place and returns its sum.
.method public static writesArg([B)I
    .registers 4
    const/4 v0, 0
    const/16 v1, 0x9
    aput-byte v1, p0, v0
    aget-byte v2, p0, v0
    return v2
.end method

# A scratch object whose toString calls Object's: identity, refused.
.method public static superToString()Ljava/lang/String;
    .registers 2
    new-instance v0, Lt/Named;
    invoke-direct {v0}, Lt/Named;-><init>()V
    invoke-virtual {v0}, Lt/Named;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# A store into a static: refused.
.method public static store()V
    .registers 2
    const/4 v0, 1
    sput v0, Lt/Tab;->V:I
    return-void
.end method

# The caller shapes of builder replay and local arrays.
.method public static caller(I)Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "a"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const/4 v2, 0x3
    new-array v3, v2, [B
    const/4 v4, 0x1
    aput-byte v4, v3, v4
    const-string v1, "b"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-static {v3}, Lt/Dec;->writesArg([B)I
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v1
    return-object v1
.end method

# A builder appended to on one branch only: not replayable.
.method public static callerCond(I)Ljava/lang/String;
    .registers 4
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    if-eqz p0, :skip
    const-string v1, "x"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :skip
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v1
    return-object v1
.end method

# An array stored on one branch only: its contents are unknown at the call.
.method public static arrCond(I)I
    .registers 5
    const/4 v0, 0x2
    new-array v1, v0, [B
    if-eqz p0, :skip
    const/4 v2, 0x1
    aput-byte v2, v1, v2
    :skip
    invoke-static {v1}, Lt/Dec;->writesArg([B)I
    move-result v3
    return v3
.end method

# Allocates an array of the given length.
.method public static bigArray(I)I
    .registers 2
    new-array v0, p0, [B
    array-length v0, v0
    return v0
.end method
