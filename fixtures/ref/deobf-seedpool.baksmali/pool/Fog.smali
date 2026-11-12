.class public final Lpool/Fog;
.super Ljava/lang/Object;
.source "Fog.java"


# static fields
.field static final CHUNK:I = 0x40

.field static final POOL:[Ljava/lang/String;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 19
    const-string v0, "\u870b\u0bb7\u2969\uf1e8\u116d\u0ba0\u2974\uf1a8\u1163\u0ba9\u2928\uf1b7\u1163\u0ba8\u2973#\ufff7\uff98\uff90\uff93\uff9b\uff99\uff96\uff8c\uff97#\u2872\uffbd\uff8a\u488a\u0be8\u2760\u77aa\u1742\u89ca\u274a\u77c3\u1741\u89d1\u2754\u77d6\u174d\u89cd\u2750#\ufff9\uff89\uff9d\uff90\uff87\uffc7\uffc9############"

    filled-new-array {v0}, [Ljava/lang/String;

    move-result-object v0

    sput-object v0, Lpool/Fog;->POOL:[Ljava/lang/String;

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 15
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static mix(J)J
    .registers 11
    .param p0, "j"    # J
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "j"
        }
    .end annotation

    .line 43
    const-wide/32 v0, 0xffff

    and-long v2, p0, v0

    long-to-int v3, v2

    int-to-short v2, v3

    .line 44
    .local v2, "lo":S
    const/16 v3, 0x10

    ushr-long v4, p0, v3

    and-long/2addr v0, v4

    long-to-int v1, v0

    int-to-short v0, v1

    .line 45
    .local v0, "hi":S
    add-int v1, v2, v0

    int-to-short v1, v1

    .line 46
    .local v1, "sum":S
    xor-int v4, v0, v2

    int-to-short v4, v4

    .line 47
    .local v4, "xor":S
    shl-int/lit8 v5, v4, 0xa

    ushr-int/lit8 v6, v4, 0x16

    or-int/2addr v5, v6

    int-to-short v5, v5

    int-to-long v5, v5

    shl-int/lit8 v7, v1, 0x9

    ushr-int/lit8 v8, v1, 0x17

    or-int/2addr v7, v8

    int-to-short v7, v7

    add-int/2addr v7, v2

    int-to-short v7, v7

    int-to-long v7, v7

    shl-long/2addr v7, v3

    or-long/2addr v5, v7

    shl-long/2addr v5, v3

    shl-int/lit8 v3, v2, 0xd

    ushr-int/lit8 v7, v2, 0x13

    or-int/2addr v3, v7

    int-to-short v3, v3

    xor-int/2addr v3, v4

    int-to-short v3, v3

    shl-int/lit8 v7, v4, 0x5

    xor-int/2addr v3, v7

    int-to-short v3, v3

    int-to-long v7, v3

    or-long/2addr v5, v7

    return-wide v5
.end method

.method public static s(J)Ljava/lang/String;
    .registers 29
    .param p0, "seed"    # J
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "seed"
        }
    .end annotation

    .line 24
    const-wide v0, 0xffffffffL

    and-long v0, p0, v0

    .line 25
    .local v0, "x":J
    const/16 v2, 0x21

    ushr-long v2, v0, v2

    xor-long/2addr v2, v0

    const-wide v4, 0x62a9d9ed799705f5L    # 1.905503099867627E167

    mul-long v2, v2, v4

    .line 26
    .local v2, "y":J
    const/16 v4, 0x1c

    ushr-long v4, v2, v4

    xor-long/2addr v4, v2

    const-wide v6, -0x34db2f5a3773ca4dL    # -9.968418789810265E53

    mul-long v4, v4, v6

    const/16 v6, 0x20

    ushr-long/2addr v4, v6

    invoke-static {v4, v5}, Lpool/Fog;->mix(J)J

    move-result-wide v4

    .line 27
    .local v4, "st":J
    ushr-long v7, v4, v6

    const-wide/32 v9, 0xffff

    and-long/2addr v7, v9

    .line 28
    .local v7, "hi":J
    invoke-static {v4, v5}, Lpool/Fog;->mix(J)J

    move-result-wide v11

    .line 29
    .local v11, "mixed":J
    ushr-long v13, p0, v6

    xor-long/2addr v13, v7

    const/16 v15, 0x10

    ushr-long v15, v11, v15

    const-wide/32 v17, -0x10000

    and-long v15, v15, v17

    xor-long/2addr v13, v15

    long-to-int v14, v13

    .line 30
    .local v14, "pos":I
    sget-object v13, Lpool/Fog;->POOL:[Ljava/lang/String;

    .line 31
    .local v13, "pool":[Ljava/lang/String;
    invoke-static {v11, v12}, Lpool/Fog;->mix(J)J

    move-result-wide v15

    div-int/lit8 v17, v14, 0x40

    const/16 v18, 0x20

    aget-object v6, v13, v17

    move-wide/from16 v19, v9

    rem-int/lit8 v9, v14, 0x40

    invoke-virtual {v6, v9}, Ljava/lang/String;->charAt(I)C

    move-result v6

    int-to-long v9, v6

    shl-long v9, v9, v18

    xor-long/2addr v9, v15

    .line 32
    .local v9, "state":J
    ushr-long v15, v9, v18

    move-wide/from16 v21, v0

    .end local v0    # "x":J
    .local v21, "x":J
    and-long v0, v15, v19

    long-to-int v1, v0

    .line 33
    .local v1, "len":I
    new-array v0, v1, [C

    .line 34
    .local v0, "out":[C
    const/4 v6, 0x0

    .local v6, "i":I
    :goto_0
    if-ge v6, v1, :cond_0

    .line 35
    add-int v15, v14, v6

    add-int/lit8 v15, v15, 0x1

    .line 36
    .local v15, "at":I
    invoke-static {v9, v10}, Lpool/Fog;->mix(J)J

    move-result-wide v16

    div-int/lit8 v23, v15, 0x40

    move/from16 v24, v1

    .end local v1    # "len":I
    .local v24, "len":I
    aget-object v1, v13, v23

    move-wide/from16 v25, v2

    .end local v2    # "y":J
    .local v25, "y":J
    rem-int/lit8 v2, v15, 0x40

    invoke-virtual {v1, v2}, Ljava/lang/String;->charAt(I)C

    move-result v1

    int-to-long v1, v1

    shl-long v1, v1, v18

    xor-long v9, v16, v1

    .line 37
    ushr-long v1, v9, v18

    and-long v1, v1, v19

    long-to-int v2, v1

    int-to-char v1, v2

    aput-char v1, v0, v6

    .line 34
    .end local v15    # "at":I
    add-int/lit8 v6, v6, 0x1

    move/from16 v1, v24

    move-wide/from16 v2, v25

    goto :goto_0

    .end local v24    # "len":I
    .end local v25    # "y":J
    .restart local v1    # "len":I
    .restart local v2    # "y":J
    :cond_0
    move/from16 v24, v1

    .line 39
    .end local v1    # "len":I
    .end local v6    # "i":I
    .restart local v24    # "len":I
    new-instance v1, Ljava/lang/String;

    invoke-direct {v1, v0}, Ljava/lang/String;-><init>([C)V

    return-object v1
.end method
