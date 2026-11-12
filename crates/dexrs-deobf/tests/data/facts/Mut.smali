# Static arrays and scalars that are not constants (DEOBF 4.3, 4.4): an array written after
# <clinit>, one passed to a program method, two fields holding one array of which one leaks,
# scalars written outside the trusted writers or beyond the prefix. C is only read through a
# member of the read-only list and stays a table.
.class public final Lf/Mut;
.super Ljava/lang/Object;

.field static A:[I
.field static B:[I
.field static C:[I
.field static D:[I
.field static E:Ljava/lang/Object;
.field static W:I
.field static R:I = 0x9
.field static Z:I

.method static constructor <clinit>()V
    .registers 3
    const/4 v0, 2
    new-array v1, v0, [I
    sput-object v1, Lf/Mut;->A:[I
    new-array v1, v0, [I
    sput-object v1, Lf/Mut;->B:[I
    new-array v1, v0, [I
    fill-array-data v1, :c
    sput-object v1, Lf/Mut;->C:[I
    new-array v1, v0, [I
    sput-object v1, Lf/Mut;->D:[I
    sput-object v1, Lf/Mut;->E:Ljava/lang/Object;
    sget v2, Lf/Mut;->W:I
    if-eqz v2, :skip
    const/4 v2, 1
    sput v2, Lf/Mut;->Z:I
    :skip
    return-void
    :c
    .array-data 4
        0x4
        0x5
    .end array-data
.end method

.method public static write()V
    .registers 3
    sget-object v0, Lf/Mut;->A:[I
    const/4 v1, 0
    const/4 v2, 7
    aput v2, v0, v1
    return-void
.end method

.method public static pass()V
    .registers 1
    sget-object v0, Lf/Mut;->B:[I
    invoke-static {v0}, Lf/Mut;->sink([I)V
    return-void
.end method

.method static sink([I)V
    .registers 1
    return-void
.end method

.method public static show()Ljava/lang/String;
    .registers 1
    sget-object v0, Lf/Mut;->C:[I
    invoke-static {v0}, Ljava/util/Arrays;->toString([I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static leak()Ljava/lang/Object;
    .registers 1
    sget-object v0, Lf/Mut;->E:Ljava/lang/Object;
    return-object v0
.end method

.method public static setW()V
    .registers 1
    const/4 v0, 3
    sput v0, Lf/Mut;->W:I
    sput v0, Lf/Mut;->R:I
    return-void
.end method
