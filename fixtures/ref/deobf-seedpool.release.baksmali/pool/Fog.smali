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
    .registers 8
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "j"
        }
    .end annotation

    const-wide/32 v0, 0xffff

    and-long v2, p0, v0

    long-to-int v3, v2

    int-to-short v2, v3

    const/16 v3, 0x10

    ushr-long/2addr p0, v3

    and-long/2addr p0, v0

    long-to-int p1, p0

    int-to-short p0, p1

    add-int p1, v2, p0

    int-to-short p1, p1

    xor-int/2addr p0, v2

    int-to-short p0, p0

    shl-int/lit8 v0, p0, 0xa

    ushr-int/lit8 v1, p0, 0x16

    or-int/2addr v0, v1

    int-to-short v0, v0

    int-to-long v0, v0

    shl-int/lit8 v4, p1, 0x9

    ushr-int/lit8 p1, p1, 0x17

    or-int/2addr p1, v4

    int-to-short p1, p1

    add-int/2addr p1, v2

    int-to-short p1, p1

    int-to-long v4, p1

    shl-long/2addr v4, v3

    or-long/2addr v0, v4

    shl-long/2addr v0, v3

    shl-int/lit8 p1, v2, 0xd

    ushr-int/lit8 v2, v2, 0x13

    or-int/2addr p1, v2

    int-to-short p1, p1

    xor-int/2addr p1, p0

    int-to-short p1, p1

    shl-int/lit8 p0, p0, 0x5

    xor-int/2addr p0, p1

    int-to-short p0, p0

    int-to-long p0, p0

    or-long/2addr p0, v0

    return-wide p0
.end method

.method public static s(J)Ljava/lang/String;
    .registers 12
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "seed"
        }
    .end annotation

    const-wide v0, 0xffffffffL

    and-long/2addr v0, p0

    const/16 v2, 0x21

    ushr-long v2, v0, v2

    xor-long/2addr v0, v2

    const-wide v2, 0x62a9d9ed799705f5L    # 1.905503099867627E167

    mul-long v0, v0, v2

    const/16 v2, 0x1c

    ushr-long v2, v0, v2

    xor-long/2addr v0, v2

    const-wide v2, -0x34db2f5a3773ca4dL    # -9.968418789810265E53

    mul-long v0, v0, v2

    const/16 v2, 0x20

    ushr-long/2addr v0, v2

    .line 26
    invoke-static {v0, v1}, Lpool/Fog;->mix(J)J

    move-result-wide v0

    ushr-long v3, v0, v2

    const-wide/32 v5, 0xffff

    and-long/2addr v3, v5

    .line 28
    invoke-static {v0, v1}, Lpool/Fog;->mix(J)J

    move-result-wide v0

    ushr-long/2addr p0, v2

    xor-long/2addr p0, v3

    const/16 v3, 0x10

    ushr-long v3, v0, v3

    const-wide/32 v7, -0x10000

    and-long/2addr v3, v7

    xor-long/2addr p0, v3

    long-to-int p1, p0

    .line 30
    sget-object p0, Lpool/Fog;->POOL:[Ljava/lang/String;

    .line 31
    invoke-static {v0, v1}, Lpool/Fog;->mix(J)J

    move-result-wide v0

    div-int/lit8 v3, p1, 0x40

    aget-object v3, p0, v3

    rem-int/lit8 v4, p1, 0x40

    invoke-virtual {v3, v4}, Ljava/lang/String;->charAt(I)C

    move-result v3

    int-to-long v3, v3

    shl-long/2addr v3, v2

    xor-long/2addr v0, v3

    ushr-long v3, v0, v2

    and-long/2addr v3, v5

    long-to-int v4, v3

    .line 33
    new-array v3, v4, [C

    const/4 v7, 0x0

    :goto_0
    if-ge v7, v4, :cond_0

    add-int v8, p1, v7

    add-int/lit8 v8, v8, 0x1

    .line 36
    invoke-static {v0, v1}, Lpool/Fog;->mix(J)J

    move-result-wide v0

    div-int/lit8 v9, v8, 0x40

    aget-object v9, p0, v9

    rem-int/lit8 v8, v8, 0x40

    invoke-virtual {v9, v8}, Ljava/lang/String;->charAt(I)C

    move-result v8

    int-to-long v8, v8

    shl-long/2addr v8, v2

    xor-long/2addr v0, v8

    ushr-long v8, v0, v2

    and-long/2addr v8, v5

    long-to-int v9, v8

    int-to-char v8, v9

    .line 37
    aput-char v8, v3, v7

    add-int/lit8 v7, v7, 0x1

    goto :goto_0

    .line 39
    :cond_0
    new-instance p0, Ljava/lang/String;

    invoke-direct {p0, v3}, Ljava/lang/String;-><init>([C)V

    return-object p0
.end method
