.class public final Lsg/Order;
.super Ljava/lang/Object;

.field static final I:Lsg/Order;
.field static J:I
.field final n:I

.method static constructor <clinit>()V
    .registers 2
    new-instance v0, Lsg/Order;
    const/4 v1, 0x7
    invoke-direct {v0, v1}, Lsg/Order;-><init>(I)V
    sput-object v0, Lsg/Order;->I:Lsg/Order;
    invoke-static {}, Lsg/Order;->g()I
    move-result v0
    sput v0, Lsg/Order;->J:I
    return-void
.end method

.method constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Lsg/Order;->n:I
    return-void
.end method

.method static g()I
    .registers 1
    sget-object v0, Lsg/Order;->I:Lsg/Order;
    iget v0, v0, Lsg/Order;->n:I
    return v0
.end method

.method public static h()I
    .registers 1
    sget-object v0, Lsg/Order;->I:Lsg/Order;
    iget v0, v0, Lsg/Order;->n:I
    return v0
.end method
