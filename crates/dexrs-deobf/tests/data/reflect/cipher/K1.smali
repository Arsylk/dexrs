# A non-final key table read back by its own <clinit> around decryptor calls (DEOBF 4.6).
.class public final Lc/K1;
.super Ljava/lang/Object;

.field static a:[J
.field static b:Ljava/lang/String;
.field static c:Ljava/lang/String;

.method static constructor <clinit>()V
    .registers 6
    const/4 v0, 0x3
    new-array v0, v0, [J
    fill-array-data v0, :d
    sput-object v0, Lc/K1;->a:[J
    sget-object v0, Lc/K1;->a:[J
    const/4 v1, 0x0
    aget-wide v2, v0, v1
    long-to-int v2, v2
    int-to-byte v2, v2
    const/4 v3, 0x1
    new-array v3, v3, [B
    aput-byte v2, v3, v1
    invoke-static {v3}, Lc/Dec;->a([B)Ljava/lang/String;
    move-result-object v3
    sput-object v3, Lc/K1;->b:Ljava/lang/String;
    sget-object v0, Lc/K1;->a:[J
    const/4 v1, 0x1
    aget-wide v2, v0, v1
    long-to-int v2, v2
    int-to-byte v2, v2
    const/4 v4, 0x1
    new-array v4, v4, [B
    const/4 v5, 0x0
    aput-byte v2, v4, v5
    invoke-static {v4}, Lc/Dec;->a([B)Ljava/lang/String;
    move-result-object v4
    sput-object v4, Lc/K1;->c:Ljava/lang/String;
    sget-object v0, Lc/K1;->a:[J
    const/4 v1, 0x2
    aget-wide v2, v0, v1
    long-to-int v2, v2
    sput-object v4, Lc/K1;->c:Ljava/lang/String;
    return-void
    :d
    .array-data 8
        0x11
        0x22
        0x33
    .end array-data
.end method
