# A <clinit> reading its own table after storing it (DEOBF 4.6).
.class public final Lc/T2;
.super Ljava/lang/Object;

.field static final T:[I
.field static X:I

.method static constructor <clinit>()V
    .registers 3
    const/4 v0, 0x3
    new-array v0, v0, [I
    fill-array-data v0, :d
    sput-object v0, Lc/T2;->T:[I
    sget-object v0, Lc/T2;->T:[I
    const/4 v1, 0x1
    aget v2, v0, v1
    add-int/lit8 v2, v2, 0x5
    sput v2, Lc/T2;->X:I
    return-void
    :d
    .array-data 4
        0x7
        0x8
        0x9
    .end array-data
.end method
