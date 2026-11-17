.class public final Lak/Use;
.super Ljava/lang/Object;
.source "Use.java"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 9
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 10
    return-void
.end method

.method public static postXor()Ljava/lang/String;
    .registers 1

    .line 24
    const/16 v0, 0x20

    new-array v0, v0, [B

    fill-array-data v0, :array_0

    invoke-static {v0}, Lak/Dec;->b([B)Ljava/lang/String;

    move-result-object v0

    return-object v0

    :array_0
    .array-data 1
        0x15t
        0x6at
        -0x2bt
        -0x22t
        -0x54t
        0x18t
        -0x6dt
        -0x39t
        -0x46t
        -0x6ct
        0x1ft
        0x65t
        -0x5t
        -0x58t
        0x57t
        0x38t
        0x70t
        0x6ft
        0x73t
        0x74t
        0x2dt
        0x78t
        0x6ft
        0x72t
        0x20t
        0x6bt
        0x65t
        0x79t
        0x20t
        0x31t
        0x36t
        0x62t
    .end array-data
.end method

.method public static secret()Ljava/lang/String;
    .registers 1

    .line 14
    const/16 v0, 0x30

    new-array v0, v0, [B

    fill-array-data v0, :array_0

    invoke-static {v0}, Lak/Dec;->a([B)Ljava/lang/String;

    move-result-object v0

    return-object v0

    :array_0
    .array-data 1
        0x5ct
        -0x79t
        0x4dt
        -0x23t
        -0xet
        -0x14t
        -0x5at
        -0x4ft
        -0x3ct
        0x3at
        -0x76t
        0x38t
        0x3ct
        -0x69t
        -0x7ft
        0x4ct
        0x7ft
        0x26t
        0x3at
        -0x12t
        -0xet
        0x1ft
        -0x1at
        -0x6et
        -0x79t
        0x10t
        0x33t
        0x15t
        0x42t
        -0x5t
        -0x15t
        0x5t
        0x64t
        0x65t
        0x78t
        0x2dt
        0x72t
        0x73t
        0x20t
        0x66t
        0x69t
        0x78t
        0x74t
        0x75t
        0x72t
        0x65t
        0x21t
        0x21t
    .end array-data
.end method
