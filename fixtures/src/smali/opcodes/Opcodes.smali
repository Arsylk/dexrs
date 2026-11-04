# Every defined Dalvik opcode at least once (224 opcodes: 0x00-0x3d, 0x44-0x72, 0x74-0x78,
# 0x7b-0xe2, 0xfa-0xff). Grouped by family; see Base, Iface and Bootstrap for the targets.
# Needs API 28 for the invoke-polymorphic/invoke-custom/const-method-* family (api file).
.class public Lfx/smali/opcodes/Opcodes;
.super Lfx/smali/opcodes/Base;
.implements Lfx/smali/opcodes/Iface;
.source "Opcodes.smali"

.field public fi:I
.field public fj:J
.field public fo:Ljava/lang/Object;
.field public fz:Z
.field public fb:B
.field public fc:C
.field public fs:S

.field public static si:I
.field public static sj:J
.field public static so:Ljava/lang/Object;
.field public static sz:Z
.field public static sb:B
.field public static sc:C
.field public static ss:S

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lfx/smali/opcodes/Base;-><init>()V
    return-void
.end method

# nop, move, move/from16, move/16, move-wide, move-wide/from16, move-wide/16,
# move-object, move-object/from16, move-object/16
.method public static moves()V
    .registers 300
    nop
    const/4 v0, 0x1
    move v1, v0
    move/16 v256, v1
    move/from16 v2, v256
    const-wide/16 v4, 0x2
    move-wide v6, v4
    move-wide/16 v256, v6
    move-wide/from16 v8, v256
    const-string v10, "s"
    move-object v11, v10
    move-object/16 v258, v11
    move-object/from16 v12, v258
    return-void
.end method

# move-result, move-result-wide, move-result-object, move-exception, return-void, throw
.method public static results()V
    .registers 4
    invoke-static {}, Lfx/smali/opcodes/Opcodes;->retInt()I
    move-result v0
    invoke-static {}, Lfx/smali/opcodes/Opcodes;->retWide()J
    move-result-wide v0
    invoke-static {}, Lfx/smali/opcodes/Opcodes;->retObject()Ljava/lang/Object;
    move-result-object v2
    :try_start
    invoke-virtual {v2}, Ljava/lang/Object;->hashCode()I
    :try_end
    .catch Ljava/lang/RuntimeException; {:try_start .. :try_end} :handler
    return-void
    :handler
    move-exception v3
    throw v3
.end method

# return
.method public static retInt()I
    .registers 1
    const/4 v0, 0x1
    return v0
.end method

# return-wide
.method public static retWide()J
    .registers 2
    const-wide/16 v0, 0x1
    return-wide v0
.end method

# return-object
.method public static retObject()Ljava/lang/Object;
    .registers 1
    const/4 v0, 0x0
    return-object v0
.end method

# const/4, const/16, const, const/high16, const-wide/16, const-wide/32, const-wide,
# const-wide/high16, const-string, const-string/jumbo, const-class, const-method-handle,
# const-method-type
.method public static consts()V
    .registers 18
    const/4 v0, -0x8
    const/16 v1, 0x7fff
    const v2, 0x12345678
    const/high16 v3, 0x7fff0000
    const-wide/16 v4, -0x8000
    const-wide/32 v6, 0x7fffffff
    const-wide v8, 0x123456789abcdefL
    const-wide/high16 v10, 0x7ff0000000000000L
    const-string v12, "plain"
    const-string/jumbo v13, "jumbo"
    const-class v14, Ljava/lang/String;
    const-method-handle v15, invoke-static@Lfx/smali/opcodes/Opcodes;->retInt()I
    const-method-type v16, (ILjava/lang/String;)V
    return-void
.end method

# const-method-handle with every method handle kind
.method public static handles()V
    .registers 1
    const-method-handle v0, static-put@Lfx/smali/opcodes/Opcodes;->si:I
    const-method-handle v0, static-get@Lfx/smali/opcodes/Opcodes;->si:I
    const-method-handle v0, instance-put@Lfx/smali/opcodes/Opcodes;->fi:I
    const-method-handle v0, instance-get@Lfx/smali/opcodes/Opcodes;->fi:I
    const-method-handle v0, invoke-static@Lfx/smali/opcodes/Opcodes;->stat(II)I
    const-method-handle v0, invoke-instance@Lfx/smali/opcodes/Opcodes;->virt(I)I
    const-method-handle v0, invoke-constructor@Lfx/smali/opcodes/Opcodes;-><init>()V
    const-method-handle v0, invoke-direct@Lfx/smali/opcodes/Opcodes;->priv(I)I
    const-method-handle v0, invoke-interface@Lfx/smali/opcodes/Iface;->call(I)I
    return-void
.end method

# monitor-enter, monitor-exit
.method public static monitors(Ljava/lang/Object;)V
    .registers 1
    monitor-enter p0
    monitor-exit p0
    return-void
.end method

# check-cast, instance-of, array-length, new-instance, new-array, filled-new-array,
# filled-new-array/range, fill-array-data
.method public static objects(Ljava/lang/Object;)[I
    .registers 9
    check-cast p0, Ljava/lang/String;
    instance-of v0, p0, Ljava/lang/CharSequence;
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    const/4 v2, 0x3
    new-array v7, v2, [I
    array-length v3, v7
    filled-new-array {v0, v2, v3}, [I
    move-result-object v7
    const/4 v1, 0x1
    const/4 v4, 0x4
    const/4 v5, 0x5
    const/4 v6, 0x6
    filled-new-array/range {v0 .. v6}, [I
    move-result-object v7
    fill-array-data v7, :table
    return-object v7
    :table
    .array-data 4
        0x1 0x2 0x3 0x4 0x5 0x6 0x7
    .end array-data
.end method

# goto, goto/16, goto/32, packed-switch, sparse-switch, if-eq, if-ne, if-lt, if-ge, if-gt,
# if-le, if-eqz, if-nez, if-ltz, if-gez, if-gtz, if-lez
.method public static branches(II)I
    .registers 3
    goto :first
    :first
    goto/16 :second
    :second
    goto/32 :third
    :third
    packed-switch p0, :packed
    sparse-switch p1, :sparse
    if-eq p0, p1, :done
    if-ne p0, p1, :done
    if-lt p0, p1, :done
    if-ge p0, p1, :done
    if-gt p0, p1, :done
    if-le p0, p1, :done
    if-eqz p0, :done
    if-nez p0, :done
    if-ltz p0, :done
    if-gez p0, :done
    if-gtz p0, :done
    if-lez p0, :done
    :done
    const/4 v0, 0x1
    return v0
    :packed
    .packed-switch 0x0
        :done
        :first
    .end packed-switch
    :sparse
    .sparse-switch
        0x1 -> :done
        0x100 -> :second
    .end sparse-switch
.end method

# cmpl-float, cmpg-float, cmpl-double, cmpg-double, cmp-long
.method public static compares(FFDDJJ)I
    .registers 14
    cmpl-float v0, p0, p1
    cmpg-float v1, p0, p1
    cmpl-double v2, p2, p3
    cmpg-double v3, p2, p3
    cmp-long v0, p4, p5
    add-int v0, v0, v1
    add-int v0, v0, v2
    add-int v0, v0, v3
    return v0
.end method

# aget, aget-wide, aget-object, aget-boolean, aget-byte, aget-char, aget-short and the aput forms
.method public static arrays([I[J[Ljava/lang/Object;[Z[B[C[S)V
    .registers 10
    const/4 v2, 0x0
    aget v0, p0, v2
    aput v0, p0, v2
    aget-wide v0, p1, v2
    aput-wide v0, p1, v2
    aget-object v0, p2, v2
    aput-object v0, p2, v2
    aget-boolean v0, p3, v2
    aput-boolean v0, p3, v2
    aget-byte v0, p4, v2
    aput-byte v0, p4, v2
    aget-char v0, p5, v2
    aput-char v0, p5, v2
    aget-short v0, p6, v2
    aput-short v0, p6, v2
    return-void
.end method

# iget/iput and sget/sput of every type
.method public fields()V
    .registers 3
    iget v0, p0, Lfx/smali/opcodes/Opcodes;->fi:I
    iput v0, p0, Lfx/smali/opcodes/Opcodes;->fi:I
    iget-wide v0, p0, Lfx/smali/opcodes/Opcodes;->fj:J
    iput-wide v0, p0, Lfx/smali/opcodes/Opcodes;->fj:J
    iget-object v0, p0, Lfx/smali/opcodes/Opcodes;->fo:Ljava/lang/Object;
    iput-object v0, p0, Lfx/smali/opcodes/Opcodes;->fo:Ljava/lang/Object;
    iget-boolean v0, p0, Lfx/smali/opcodes/Opcodes;->fz:Z
    iput-boolean v0, p0, Lfx/smali/opcodes/Opcodes;->fz:Z
    iget-byte v0, p0, Lfx/smali/opcodes/Opcodes;->fb:B
    iput-byte v0, p0, Lfx/smali/opcodes/Opcodes;->fb:B
    iget-char v0, p0, Lfx/smali/opcodes/Opcodes;->fc:C
    iput-char v0, p0, Lfx/smali/opcodes/Opcodes;->fc:C
    iget-short v0, p0, Lfx/smali/opcodes/Opcodes;->fs:S
    iput-short v0, p0, Lfx/smali/opcodes/Opcodes;->fs:S
    sget v0, Lfx/smali/opcodes/Opcodes;->si:I
    sput v0, Lfx/smali/opcodes/Opcodes;->si:I
    sget-wide v0, Lfx/smali/opcodes/Opcodes;->sj:J
    sput-wide v0, Lfx/smali/opcodes/Opcodes;->sj:J
    sget-object v0, Lfx/smali/opcodes/Opcodes;->so:Ljava/lang/Object;
    sput-object v0, Lfx/smali/opcodes/Opcodes;->so:Ljava/lang/Object;
    sget-boolean v0, Lfx/smali/opcodes/Opcodes;->sz:Z
    sput-boolean v0, Lfx/smali/opcodes/Opcodes;->sz:Z
    sget-byte v0, Lfx/smali/opcodes/Opcodes;->sb:B
    sput-byte v0, Lfx/smali/opcodes/Opcodes;->sb:B
    sget-char v0, Lfx/smali/opcodes/Opcodes;->sc:C
    sput-char v0, Lfx/smali/opcodes/Opcodes;->sc:C
    sget-short v0, Lfx/smali/opcodes/Opcodes;->ss:S
    sput-short v0, Lfx/smali/opcodes/Opcodes;->ss:S
    return-void
.end method

# invoke-virtual, invoke-super, invoke-direct, invoke-static, invoke-interface and the
# /range forms (seven argument registers)
.method public invokes(Lfx/smali/opcodes/Iface;)I
    .registers 9
    const/4 v1, 0x1
    const/4 v2, 0x2
    const/4 v3, 0x3
    const/4 v4, 0x4
    const/4 v5, 0x5
    const/4 v6, 0x6
    invoke-virtual {p0, v1}, Lfx/smali/opcodes/Opcodes;->virt(I)I
    invoke-super {p0, v1}, Lfx/smali/opcodes/Base;->virt(I)I
    invoke-direct {p0, v1}, Lfx/smali/opcodes/Opcodes;->priv(I)I
    invoke-static {v1, v2}, Lfx/smali/opcodes/Opcodes;->stat(II)I
    invoke-interface {p1, v1}, Lfx/smali/opcodes/Iface;->call(I)I
    move-object v0, p0
    invoke-virtual/range {v0 .. v6}, Lfx/smali/opcodes/Opcodes;->many(IIIIII)I
    invoke-super/range {v0 .. v6}, Lfx/smali/opcodes/Base;->many(IIIIII)I
    invoke-direct/range {v0 .. v6}, Lfx/smali/opcodes/Opcodes;->pmany(IIIIII)I
    invoke-static/range {v1 .. v6}, Lfx/smali/opcodes/Opcodes;->smany(IIIIII)I
    move-object v0, p1
    invoke-interface/range {v0 .. v6}, Lfx/smali/opcodes/Iface;->imany(IIIIII)I
    move-result v0
    return v0
.end method

.method public virt(I)I
    .registers 2
    return p1
.end method

.method private priv(I)I
    .registers 2
    return p1
.end method

.method public static stat(II)I
    .registers 3
    add-int v0, p0, p1
    return v0
.end method

.method public many(IIIIII)I
    .registers 8
    add-int v0, p1, p6
    return v0
.end method

.method private pmany(IIIIII)I
    .registers 8
    sub-int v0, p1, p6
    return v0
.end method

.method public static smany(IIIIII)I
    .registers 7
    mul-int v0, p0, p5
    return v0
.end method

.method public call(I)I
    .registers 2
    return p1
.end method

.method public imany(IIIIII)I
    .registers 7
    return p6
.end method

# neg-int, not-int, neg-long, not-long, neg-float, neg-double, int-to-long, int-to-float,
# int-to-double, long-to-int, long-to-float, long-to-double, float-to-int, float-to-long,
# float-to-double, double-to-int, double-to-long, double-to-float, int-to-byte,
# int-to-char, int-to-short
.method public static unary(IJFD)V
    .registers 12
    neg-int v0, p0
    not-int v0, p0
    neg-long v0, p1
    not-long v0, p1
    neg-float v0, p2
    neg-double v0, p3
    int-to-long v0, p0
    int-to-float v0, p0
    int-to-double v0, p0
    long-to-int v0, p1
    long-to-float v0, p1
    long-to-double v0, p1
    float-to-int v0, p2
    float-to-long v0, p2
    float-to-double v0, p2
    double-to-int v0, p3
    double-to-long v0, p3
    double-to-float v0, p3
    int-to-byte v0, p0
    int-to-char v0, p0
    int-to-short v0, p0
    return-void
.end method

# the 32 three-register binary operators
.method public static binary(IIJJFFDD)V
    .registers 16
    add-int v0, p0, p1
    sub-int v0, p0, p1
    mul-int v0, p0, p1
    div-int v0, p0, p1
    rem-int v0, p0, p1
    and-int v0, p0, p1
    or-int v0, p0, p1
    xor-int v0, p0, p1
    shl-int v0, p0, p1
    shr-int v0, p0, p1
    ushr-int v0, p0, p1
    add-long v0, p2, p3
    sub-long v0, p2, p3
    mul-long v0, p2, p3
    div-long v0, p2, p3
    rem-long v0, p2, p3
    and-long v0, p2, p3
    or-long v0, p2, p3
    xor-long v0, p2, p3
    shl-long v0, p2, p0
    shr-long v0, p2, p0
    ushr-long v0, p2, p0
    add-float v0, p4, p5
    sub-float v0, p4, p5
    mul-float v0, p4, p5
    div-float v0, p4, p5
    rem-float v0, p4, p5
    add-double v0, p6, p7
    sub-double v0, p6, p7
    mul-double v0, p6, p7
    div-double v0, p6, p7
    rem-double v0, p6, p7
    return-void
.end method

# the 32 two-address binary operators
.method public static binary2addr(IIJJFFDD)V
    .registers 16
    add-int/2addr p0, p1
    sub-int/2addr p0, p1
    mul-int/2addr p0, p1
    div-int/2addr p0, p1
    rem-int/2addr p0, p1
    and-int/2addr p0, p1
    or-int/2addr p0, p1
    xor-int/2addr p0, p1
    shl-int/2addr p0, p1
    shr-int/2addr p0, p1
    ushr-int/2addr p0, p1
    add-long/2addr p2, p3
    sub-long/2addr p2, p3
    mul-long/2addr p2, p3
    div-long/2addr p2, p3
    rem-long/2addr p2, p3
    and-long/2addr p2, p3
    or-long/2addr p2, p3
    xor-long/2addr p2, p3
    shl-long/2addr p2, p0
    shr-long/2addr p2, p0
    ushr-long/2addr p2, p0
    add-float/2addr p4, p5
    sub-float/2addr p4, p5
    mul-float/2addr p4, p5
    div-float/2addr p4, p5
    rem-float/2addr p4, p5
    add-double/2addr p6, p7
    sub-double/2addr p6, p7
    mul-double/2addr p6, p7
    div-double/2addr p6, p7
    rem-double/2addr p6, p7
    return-void
.end method

# add-int/lit16, rsub-int, mul-int/lit16, div-int/lit16, rem-int/lit16, and-int/lit16,
# or-int/lit16, xor-int/lit16
.method public static lit16(I)V
    .registers 2
    add-int/lit16 v0, p0, 0x1234
    rsub-int v0, p0, -0x1234
    mul-int/lit16 v0, p0, 0x7fff
    div-int/lit16 v0, p0, -0x8000
    rem-int/lit16 v0, p0, 0x100
    and-int/lit16 v0, p0, 0xff0
    or-int/lit16 v0, p0, 0x1000
    xor-int/lit16 v0, p0, 0x5555
    return-void
.end method

# add-int/lit8, rsub-int/lit8, mul-int/lit8, div-int/lit8, rem-int/lit8, and-int/lit8,
# or-int/lit8, xor-int/lit8, shl-int/lit8, shr-int/lit8, ushr-int/lit8
.method public static lit8(I)V
    .registers 2
    add-int/lit8 v0, p0, 0x12
    rsub-int/lit8 v0, p0, -0x12
    mul-int/lit8 v0, p0, 0x7f
    div-int/lit8 v0, p0, -0x80
    rem-int/lit8 v0, p0, 0x10
    and-int/lit8 v0, p0, 0xf
    or-int/lit8 v0, p0, 0x40
    xor-int/lit8 v0, p0, 0x55
    shl-int/lit8 v0, p0, 0x3
    shr-int/lit8 v0, p0, 0x1f
    ushr-int/lit8 v0, p0, 0x1
    return-void
.end method

# invoke-polymorphic, invoke-polymorphic/range
.method public static polymorphic(Ljava/lang/invoke/MethodHandle;Ljava/lang/String;)I
    .registers 6
    invoke-polymorphic {p0, p1}, Ljava/lang/invoke/MethodHandle;->invoke([Ljava/lang/Object;)Ljava/lang/Object;, (Ljava/lang/String;)I
    move-result v0
    move-object v1, p0
    move-object v2, p1
    const/4 v3, 0x1
    invoke-polymorphic/range {v1 .. v3}, Ljava/lang/invoke/MethodHandle;->invokeExact([Ljava/lang/Object;)Ljava/lang/Object;, (Ljava/lang/String;I)I
    move-result v1
    add-int v0, v0, v1
    return v0
.end method

# invoke-custom, invoke-custom/range with call sites carrying every extra-argument kind
.method public static custom(II)I
    .registers 4
    invoke-custom {p0, p1}, call_site_add("add", (II)I, 0x7, 0x123456789L, 1.5f, 2.5, "extra", Lfx/smali/opcodes/Opcodes;, (I)V, invoke-static@Lfx/smali/opcodes/Opcodes;->stat(II)I)@Lfx/smali/opcodes/Bootstrap;->bsm(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;IJFDLjava/lang/String;Ljava/lang/Class;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;)Ljava/lang/invoke/CallSite;
    move-result v0
    invoke-custom/range {p0 .. p1}, call_site_mul("mul", (II)I)@Lfx/smali/opcodes/Bootstrap;->simple(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;
    move-result v1
    add-int v0, v0, v1
    return v0
.end method
