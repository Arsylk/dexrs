.class public final Lgs/Use;
.super Ljava/lang/Object;
.source "SourceFile"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 6
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static host()Ljava/lang/String;
    .registers 16

    .line 17
    sget-object v0, Lgs/Settings;->K:[J

    const/4 v1, 0x0

    aget-wide v2, v0, v1

    long-to-int v4, v2

    const v5, 0x4b681eb3    # 1.5212211E7f

    xor-int/2addr v4, v5

    int-to-char v4, v4

    const/4 v5, 0x1

    .line 18
    aget-wide v6, v0, v5

    long-to-int v8, v6

    const v9, 0x23dc331f

    xor-int/2addr v8, v9

    int-to-char v8, v8

    const/4 v9, 0x2

    .line 19
    aget-wide v10, v0, v9

    long-to-int v0, v10

    const v12, 0x2724307d

    xor-int/2addr v0, v12

    int-to-char v0, v0

    long-to-int v12, v2

    const v13, 0x5b601efe

    xor-int/2addr v12, v13

    int-to-char v12, v12

    long-to-int v13, v6

    const v14, 0x7d1a3315

    xor-int/2addr v13, v14

    int-to-char v13, v13

    long-to-int v14, v10

    const v15, 0x147d3075

    xor-int/2addr v14, v15

    int-to-char v14, v14

    long-to-int v3, v2

    const v2, 0x1f211eb3

    xor-int/2addr v3, v2

    int-to-char v2, v3

    long-to-int v3, v6

    const v6, 0x6c143318

    xor-int/2addr v3, v6

    int-to-char v3, v3

    long-to-int v6, v10

    const v7, 0x1e273076

    xor-int/2addr v6, v7

    int-to-char v6, v6

    const/16 v7, 0x9

    .line 25
    new-array v7, v7, [C

    aput-char v4, v7, v1

    aput-char v8, v7, v5

    aput-char v0, v7, v9

    const/4 v0, 0x3

    aput-char v12, v7, v0

    const/4 v0, 0x4

    aput-char v13, v7, v0

    const/4 v0, 0x5

    aput-char v14, v7, v0

    const/4 v0, 0x6

    aput-char v2, v7, v0

    const/4 v0, 0x7

    aput-char v3, v7, v0

    const/16 v0, 0x8

    aput-char v6, v7, v0

    .line 26
    new-instance v0, Ljava/lang/String;

    invoke-direct {v0, v7}, Ljava/lang/String;-><init>([C)V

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
