# The same, but the table goes to a program method (DEOBF 4.4: mutable): no read recorded.
.class public final Lc/T3;
.super Ljava/lang/Object;

.field static final T:[I

.method static constructor <clinit>()V
    .registers 3
    const/4 v0, 0x2
    new-array v0, v0, [I
    fill-array-data v0, :d
    sput-object v0, Lc/T3;->T:[I
    sget-object v0, Lc/T3;->T:[I
    invoke-static {v0}, Lc/T3;->use([I)V
    const/4 v1, 0x1
    aget v2, v0, v1
    return-void
    :d
    .array-data 4
        0x1
        0x2
    .end array-data
.end method

.method static use([I)V
    .registers 1
    return-void
.end method
