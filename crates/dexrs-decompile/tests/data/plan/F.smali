# Two methods with one parameter list, and a lambda method.
.class public Lt/F;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public get()I
    .registers 2
    const/4 v0, 1
    return v0
.end method

.method public get()Ljava/lang/String;
    .registers 2
    const-string v0, "one"
    return-object v0
.end method

.method private static synthetic lambda$x$0()V
    .registers 0
    return-void
.end method

.method public static run()V
    .registers 0
    invoke-static {}, Lt/F;->lambda$x$0()V
    return-void
.end method
