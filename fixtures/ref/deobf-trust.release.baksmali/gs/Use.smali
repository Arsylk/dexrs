.class public final Lgs/Use;
.super Ljava/lang/Object;
.source "Use.java"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 6
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static host()Ljava/lang/String;
    .registers 14

    .line 17
    sget-object v0, Lgs/Settings;->K:[J

    const/4 v1, 0x0

    aget-wide v2, v0, v1

    long-to-int v0, v2

    const v2, 0x4b681eb3    # 1.5212211E7f

    xor-int/2addr v0, v2

    int-to-char v0, v0

    .line 18
    sget-object v2, Lgs/Settings;->K:[J

    const/4 v3, 0x1

    aget-wide v4, v2, v3

    long-to-int v2, v4

    const v4, 0x23dc331f

    xor-int/2addr v2, v4

    int-to-char v2, v2

    .line 19
    sget-object v4, Lgs/Settings;->K:[J

    const/4 v5, 0x2

    aget-wide v6, v4, v5

    long-to-int v4, v6

    const v6, 0x2724307d

    xor-int/2addr v4, v6

    int-to-char v4, v4

    .line 20
    sget-object v6, Lgs/Settings;->K:[J

    aget-wide v7, v6, v1

    long-to-int v6, v7

    const v7, 0x5b601efe

    xor-int/2addr v6, v7

    int-to-char v6, v6

    .line 21
    sget-object v7, Lgs/Settings;->K:[J

    aget-wide v8, v7, v3

    long-to-int v7, v8

    const v8, 0x7d1a3315

    xor-int/2addr v7, v8

    int-to-char v7, v7

    .line 22
    sget-object v8, Lgs/Settings;->K:[J

    aget-wide v9, v8, v5

    long-to-int v8, v9

    const v9, 0x147d3075

    xor-int/2addr v8, v9

    int-to-char v8, v8

    .line 23
    sget-object v9, Lgs/Settings;->K:[J

    aget-wide v10, v9, v1

    long-to-int v9, v10

    const v10, 0x1f211eb3

    xor-int/2addr v9, v10

    int-to-char v9, v9

    .line 24
    sget-object v10, Lgs/Settings;->K:[J

    aget-wide v11, v10, v3

    long-to-int v10, v11

    const v11, 0x6c143318

    xor-int/2addr v10, v11

    int-to-char v10, v10

    .line 25
    sget-object v11, Lgs/Settings;->K:[J

    aget-wide v12, v11, v5

    long-to-int v11, v12

    const v12, 0x1e273076

    xor-int/2addr v11, v12

    int-to-char v11, v11

    const/16 v12, 0x9

    new-array v12, v12, [C

    aput-char v0, v12, v1

    aput-char v2, v12, v3

    aput-char v4, v12, v5

    const/4 v0, 0x3

    aput-char v6, v12, v0

    const/4 v0, 0x4

    aput-char v7, v12, v0

    const/4 v0, 0x5

    aput-char v8, v12, v0

    const/4 v0, 0x6

    aput-char v9, v12, v0

    const/4 v0, 0x7

    aput-char v10, v12, v0

    const/16 v0, 0x8

    aput-char v11, v12, v0

    .line 26
    new-instance v0, Ljava/lang/String;

    invoke-direct {v0, v12}, Ljava/lang/String;-><init>([C)V

    return-object v0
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
