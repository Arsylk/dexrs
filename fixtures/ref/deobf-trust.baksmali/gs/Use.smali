.class public final Lgs/Use;
.super Ljava/lang/Object;
.source "Use.java"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 6
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 7
    return-void
.end method

.method public static host()Ljava/lang/String;
    .registers 7

    .line 16
    const/16 v0, 0x9

    new-array v0, v0, [C

    .line 17
    .local v0, "c":[C
    sget-object v1, Lgs/Settings;->K:[J

    const/4 v2, 0x0

    aget-wide v3, v1, v2

    long-to-int v1, v3

    const v3, 0x4b681eb3    # 1.5212211E7f

    xor-int/2addr v1, v3

    int-to-char v1, v1

    aput-char v1, v0, v2

    .line 18
    sget-object v1, Lgs/Settings;->K:[J

    const/4 v3, 0x1

    aget-wide v4, v1, v3

    long-to-int v1, v4

    const v4, 0x23dc331f

    xor-int/2addr v1, v4

    int-to-char v1, v1

    aput-char v1, v0, v3

    .line 19
    sget-object v1, Lgs/Settings;->K:[J

    const/4 v4, 0x2

    aget-wide v5, v1, v4

    long-to-int v1, v5

    const v5, 0x2724307d

    xor-int/2addr v1, v5

    int-to-char v1, v1

    aput-char v1, v0, v4

    .line 20
    sget-object v1, Lgs/Settings;->K:[J

    aget-wide v5, v1, v2

    long-to-int v1, v5

    const v5, 0x5b601efe

    xor-int/2addr v1, v5

    int-to-char v1, v1

    const/4 v5, 0x3

    aput-char v1, v0, v5

    .line 21
    sget-object v1, Lgs/Settings;->K:[J

    aget-wide v5, v1, v3

    long-to-int v1, v5

    const v5, 0x7d1a3315

    xor-int/2addr v1, v5

    int-to-char v1, v1

    const/4 v5, 0x4

    aput-char v1, v0, v5

    .line 22
    sget-object v1, Lgs/Settings;->K:[J

    aget-wide v5, v1, v4

    long-to-int v1, v5

    const v5, 0x147d3075

    xor-int/2addr v1, v5

    int-to-char v1, v1

    const/4 v5, 0x5

    aput-char v1, v0, v5

    .line 23
    sget-object v1, Lgs/Settings;->K:[J

    aget-wide v5, v1, v2

    long-to-int v1, v5

    const v2, 0x1f211eb3

    xor-int/2addr v1, v2

    int-to-char v1, v1

    const/4 v2, 0x6

    aput-char v1, v0, v2

    .line 24
    sget-object v1, Lgs/Settings;->K:[J

    aget-wide v2, v1, v3

    long-to-int v1, v2

    const v2, 0x6c143318

    xor-int/2addr v1, v2

    int-to-char v1, v1

    const/4 v2, 0x7

    aput-char v1, v0, v2

    .line 25
    sget-object v1, Lgs/Settings;->K:[J

    aget-wide v2, v1, v4

    long-to-int v1, v2

    const v2, 0x1e273076

    xor-int/2addr v1, v2

    int-to-char v1, v1

    const/16 v2, 0x8

    aput-char v1, v0, v2

    .line 26
    new-instance v1, Ljava/lang/String;

    invoke-direct {v1, v0}, Ljava/lang/String;-><init>([C)V

    return-object v1
.end method

.method public static port()I
    .registers 3

    .line 11
    sget-object v0, Lgs/Settings;->K:[J

    const/4 v1, 0x1

    aget-wide v1, v0, v1

    long-to-int v0, v1

    const v1, 0x72e91382

    xor-int/2addr v0, v1

    return v0
.end method
