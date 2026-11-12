# Tables, scalars and pools from the straight-line prefix of <clinit> (DEOBF 4.5, 10.7), a dex
# static value (10.5), and only the uses 4.4 allows.
.class public final Lf/Pool;
.super Ljava/lang/Object;

.field public static final K:I = 0x7
.field static T:[I
.field static N:[Ljava/lang/String;
.field static S:Ljava/lang/String;
.field static L:J
.field static BIG:[I

.method static constructor <clinit>()V
    .registers 4
    const/4 v0, 3
    new-array v0, v0, [I
    fill-array-data v0, :t
    sput-object v0, Lf/Pool;->T:[I
    const-string v1, "a"
    const-string v2, "b"
    filled-new-array {v1, v2}, [Ljava/lang/String;
    move-result-object v1
    sput-object v1, Lf/Pool;->N:[Ljava/lang/String;
    const-string v1, "hello"
    sput-object v1, Lf/Pool;->S:Ljava/lang/String;
    const-wide v2, 0x123456789L
    sput-wide v2, Lf/Pool;->L:J
    const/16 v0, 100
    new-array v0, v0, [I
    sput-object v0, Lf/Pool;->BIG:[I
    return-void
    :t
    .array-data 4
        0x1
        0x2
        0x3
    .end array-data
.end method

.method public static read()I
    .registers 2
    sget-object v0, Lf/Pool;->T:[I
    const/4 v1, 1
    aget v0, v0, v1
    return v0
.end method

.method public static readN()Ljava/lang/String;
    .registers 2
    sget-object v0, Lf/Pool;->N:[Ljava/lang/String;
    const/4 v1, 0
    aget-object v0, v0, v1
    return-object v0
.end method

.method public static len()I
    .registers 1
    sget-object v0, Lf/Pool;->BIG:[I
    array-length v0, v0
    return v0
.end method
