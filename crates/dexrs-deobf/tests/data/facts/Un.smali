# The test's lifter refuses bad(): the class has an unscanned method (DEOBF 4.1).
.class public final Lf/Un;
.super Ljava/lang/Object;

.field public static Z:I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 1
    sput v0, Lf/Un;->Z:I
    return-void
.end method

.method public static bad()V
    .registers 1
    const/4 v0, 2
    sput v0, Lf/Un;->Z:I
    return-void
.end method
