.class public Lr8/Reg;
.super Ljava/lang/Object;

.field public static seen:Ljava/lang/String;

.method public static add(Ljava/lang/Object;)V
    .registers 2
    instance-of v0, p0, Lr8/C9;
    if-eqz v0, :done
    check-cast p0, Lr8/C9;
    invoke-virtual {p0}, Lr8/C9;->get()Ljava/lang/String;
    move-result-object v0
    sput-object v0, Lr8/Reg;->seen:Ljava/lang/String;
    :done
    return-void
.end method

.method public static tick()V
    .registers 0
    return-void
.end method
