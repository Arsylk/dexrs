.class public final Lf/Cyc2;
.super Ljava/lang/Object;

.field static Y:I

.method static constructor <clinit>()V
    .registers 1
    invoke-static {}, Lf/Cyc;->readX()Ljava/lang/String;
    invoke-static {}, Lf/Cyc;->readX2()Ljava/lang/String;
    const/4 v0, 1
    sput v0, Lf/Cyc2;->Y:I
    return-void
.end method
