# See Fo.smali. The R8-renamed synthetic outer field `b` is stored from the first parameter
# before super() and read only through `this`.
.class public final Lt/Fo$In;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lt/Fo;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x11
    name = "In"
.end annotation

.field final synthetic b:Lt/Fo;

.field public final n:I

.method public constructor <init>(Lt/Fo;I)V
    .registers 3
    iput-object p1, p0, Lt/Fo$In;->b:Lt/Fo;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p2, p0, Lt/Fo$In;->n:I
    return-void
.end method

.method public outer()Lt/Fo;
    .registers 2
    iget-object v0, p0, Lt/Fo$In;->b:Lt/Fo;
    return-object v0
.end method
