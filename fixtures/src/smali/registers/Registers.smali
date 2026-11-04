# Register-number boundaries: the 4-bit forms up to v15, the 8-bit forms up to v255, the
# 16-bit forms up to v65534 (the largest register a method can declare), wide pairs that
# straddle those boundaries, and argument lists that need the /range forms.
.class public Lfx/smali/registers/Registers;
.super Ljava/lang/Object;
.source "Registers.smali"

.field public f:I
.field public w:J

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# v15 is the last register the 4-bit forms can name; v16 needs /from16
.method public static nibble()V
    .registers 17
    const/4 v15, 0x7
    const/4 v14, 0x1
    move v15, v14
    add-int/2addr v15, v14
    add-int v15, v15, v14
    if-eq v15, v14, :here
    :here
    move/from16 v16, v15
    move/from16 v15, v16
    const/4 v0, 0x2
    new-array v13, v0, [I
    aget v15, v13, v14
    aput v15, v13, v14
    int-to-long v0, v15
    neg-int v15, v14
    return-void
.end method

# v255 is the last register the 8-bit forms can name; v256 needs the /16 forms
.method public static byteWide()V
    .registers 260
    const/16 v255, 0x7fff
    const/16 v254, 0x1
    move/from16 v255, v254
    add-int v255, v255, v254
    add-int/lit8 v255, v254, 0x5
    add-int/lit16 v15, v14, 0x500
    const/16 v1, 0x3
    new-array v13, v1, [I
    aget v255, v13, v254
    aput v255, v13, v254
    if-eqz v255, :here
    :here
    const-string v255, "s"
    move-object/from16 v252, v255
    move/16 v256, v255
    move/from16 v255, v256
    move/16 v257, v256
    const/16 v0, 0x1
    return-void
.end method

# v65534 is the highest register a 16-bit operand can address in a 65535-register frame
.method public static full()V
    .registers 65535
    const/4 v0, 0x1
    move/16 v65534, v0
    move/from16 v1, v65534
    move/16 v65533, v65534
    const-wide/16 v2, 0x2
    move-wide/16 v65532, v2
    move-wide/from16 v4, v65532
    move-wide/16 v65530, v65532
    const-string v6, "far"
    move-object/16 v65534, v6
    move-object/from16 v7, v65534
    move-object/16 v65533, v65534
    return-void
.end method

# wide pairs straddling the 4-bit boundary (v15/v16) and the 8-bit boundary (v255/v256)
.method public static straddle()V
    .registers 260
    const-wide/16 v0, 0x1
    move-wide v14, v0
    move-wide/from16 v15, v0
    move-wide/from16 v0, v15
    move-wide/from16 v255, v0
    move-wide/16 v0, v255
    move-wide/16 v256, v0
    move-wide/16 v255, v256
    const-wide/16 v15, 0x2
    const-wide v255, 0x123456789abcdefL
    const-wide/high16 v254, 0x4000000000000000L
    long-to-int v0, v15
    add-long v15, v15, v0
    add-long/2addr v0, v14
    return-void
.end method

# registers in a 65535-register frame written by every 16-bit register form
.method public static formsAt65534()V
    .registers 65535
    const/4 v0, 0x1
    move/16 v65534, v0
    move/16 v0, v65534
    move/from16 v255, v65534
    const-wide/16 v2, 0x1
    move-wide/16 v65533, v2
    move-wide/from16 v2, v65533
    const-string v4, "x"
    move-object/16 v65534, v4
    move-object/from16 v255, v65534
    return-void
.end method

# six and seven arguments force the /range invoke forms
.method public static six(IIIIII)I
    .registers 6
    return p5
.end method

.method public seven(IIIIII)I
    .registers 7
    return p6
.end method

.method public static sixWide(JJJ)J
    .registers 6
    return-wide p0
.end method

.method public rangeCalls()I
    .registers 20
    const/4 v0, 0x1
    const/4 v1, 0x2
    const/4 v2, 0x3
    const/4 v3, 0x4
    const/4 v4, 0x5
    const/4 v5, 0x6
    invoke-static/range {v0 .. v5}, Lfx/smali/registers/Registers;->six(IIIIII)I
    move-result v6
    invoke-static {v0, v1, v2, v3, v4}, Lfx/smali/registers/Registers;->five(IIIII)I
    move-result v7
    move-object/from16 v8, p0
    move v9, v0
    move v10, v1
    move v11, v2
    move v12, v3
    move v13, v4
    move v14, v5
    invoke-virtual/range {v8 .. v14}, Lfx/smali/registers/Registers;->seven(IIIIII)I
    move-result v15
    const-wide/16 v9, 0x1
    const-wide/16 v11, 0x2
    const-wide/16 v13, 0x3
    invoke-static/range {v9 .. v14}, Lfx/smali/registers/Registers;->sixWide(JJJ)J
    move-result-wide v9
    invoke-virtual/range {p0 .. p0}, Lfx/smali/registers/Registers;->hashCode()I
    move-result v11
    add-int v6, v6, v7
    add-int v6, v6, v15
    add-int v6, v6, v11
    return v6
.end method

.method public static five(IIIII)I
    .registers 5
    return p4
.end method

# range invoke whose first register is above 255
.method public static farRange()I
    .registers 300
    const/4 v0, 0x1
    move/16 v290, v0
    move/16 v291, v0
    move/16 v292, v0
    move/16 v293, v0
    move/16 v294, v0
    move/16 v295, v0
    invoke-static/range {v290 .. v295}, Lfx/smali/registers/Registers;->six(IIIIII)I
    move-result v0
    return v0
.end method

# instance field access with 4-bit registers at the top of the nibble range
.method public fieldsAtFifteen()V
    .registers 16
    move-object v15, p0
    iget v14, v15, Lfx/smali/registers/Registers;->f:I
    iput v14, v15, Lfx/smali/registers/Registers;->f:I
    iget-wide v12, v15, Lfx/smali/registers/Registers;->w:J
    iput-wide v12, v15, Lfx/smali/registers/Registers;->w:J
    instance-of v14, v15, Lfx/smali/registers/Registers;
    new-array v13, v14, [I
    return-void
.end method

# a method whose parameters start at an odd register so that wide parameters are unaligned
.method public static oddParams(IJIJ)J
    .registers 9
    move-wide v0, p1
    add-long/2addr v0, p3
    int-to-long v2, p0
    add-long/2addr v0, v2
    int-to-long v2, p2
    add-long/2addr v0, v2
    return-wide v0
.end method
