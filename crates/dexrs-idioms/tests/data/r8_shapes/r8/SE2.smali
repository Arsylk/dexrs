.class public Lr8/SE2;
.super Lr8/SE;

.field public static last:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 3
    const/4 v0, 0x0
    invoke-direct {p0, p1, v0}, Lr8/SE;-><init>(Ljava/lang/String;Ljava/lang/Object;)V
    return-void
.end method

.method protected finalize()V
    .registers 2
    invoke-virtual {p0}, Lr8/SE;->get()Ljava/lang/String;
    move-result-object v0
    sput-object v0, Lr8/SE2;->last:Ljava/lang/String;
    return-void
.end method
