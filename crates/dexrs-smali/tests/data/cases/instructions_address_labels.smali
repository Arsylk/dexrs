.class public Lfx/Insns;
.super Ljava/lang/Object;


# virtual methods
.method public main(IJ)V
    .registers 257

    nop

    const/4 v0, -0x1

    const/16 v1, 0x7fff

    const v2, 0x3fc00000    # 1.5f

    const/high16 v3, 0x40490000    # 3.140625f

    const-wide/16 v4, -0x1

    const-wide/32 v4, -0x80000000

    const-wide v4, 0x3ff8000000000000L    # 1.5

    const-wide/high16 v4, 0x7ff0000000000000L    # Double.POSITIVE_INFINITY

    const-string v0, "hi\n"

    const-class v0, Ljava/lang/Object;

    check-cast v0, Ljava/lang/Object;

    instance-of v1, v0, Ljava/lang/Object;

    new-instance v0, Ljava/lang/Object;

    new-array v0, v1, [I

    filled-new-array {v0, v1, v2}, [Ljava/lang/Object;

    filled-new-array/range {v0 .. v2}, [Ljava/lang/Object;

    iget v1, v6, Lfx/Insns;->f:I

    sput-wide v4, Lfx/Insns;->s:J

    invoke-virtual {v6, v1}, Lfx/Insns;->v(I)V

    invoke-static/range {v4 .. v8}, Lfx/Insns;->st(JIIII)J

    move-result-wide v4

    move v1, v2

    move/from16 v0, v7

    move/16 p3, v2

    add-int v0, v1, v2

    add-int/2addr v0, v1

    add-int/lit8 v0, v1, -0x2

    rsub-int v0, v1, 0x100

    if-eq v0, v1, :cond_44

    if-eqz v0, :cond_44

    goto :goto_44

    :cond_44
    :goto_44
    nop

    goto/16 :goto_47

    :goto_47
    nop

    goto/32 :goto_47

    return-void
.end method
