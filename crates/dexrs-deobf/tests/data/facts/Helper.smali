# Class-init helpers (DEOBF 10.4): init$0 is called only from <clinit> and its store is
# trusted; init$1 is also called from other(), so its store is not.
.class public final Lf/Helper;
.super Ljava/lang/Object;

.field static P:Ljava/lang/String;
.field static Q:Ljava/lang/String;

.method static constructor <clinit>()V
    .registers 0
    invoke-static {}, Lf/Helper;->init$0()V
    invoke-static {}, Lf/Helper;->init$1()V
    return-void
.end method

.method static init$0()V
    .registers 1
    const-string v0, "p"
    sput-object v0, Lf/Helper;->P:Ljava/lang/String;
    return-void
.end method

.method static init$1()V
    .registers 1
    const-string v0, "q"
    sput-object v0, Lf/Helper;->Q:Ljava/lang/String;
    return-void
.end method

.method public static other()V
    .registers 0
    invoke-static {}, Lf/Helper;->init$1()V
    return-void
.end method
